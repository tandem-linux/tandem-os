#!/usr/bin/env python3
"""Paired, offline BGE retrieval on authored multi-topic Chinese documents."""
import argparse
import hashlib
import json
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import benchmark
import bge_zh

# Each document contains three unrelated reports. Rotate them through the same
# three regions, so a change in position is not confused with a change of topic.
TOPICS = [
    [
        ("泳池重新开放前，救生员检查浮板与救生圈，教练在浅水区给初学者讲解换气和蛙泳动作。未成年人在深水道练习需要监护人陪同。", "学习游泳怎样呼吸"),
        ("老旧公寓墙角有水渍，物业检查屋顶防水层和楼上卫生间的排水管，等外墙干燥后再补墙漆。维修单需要标明渗漏的具体位置。", "天花板漏水找谁维修"),
        ("出差回来后，员工应把交通票据和酒店发票交到财务室。报销表上要写清差旅日期、出发地点和交通方式，超出标准的费用需经理说明。", "住宿费怎么申请退款"),
    ],
    [
        ("阳台上种的番茄开始开花了，给每棵幼苗绑上竹竿，早晨检查盆土湿度。叶子发黄可能与排水和肥料有关，浇灌时尽量避开花瓣。", "西红柿开花后如何养护"),
        ("自行车在陡坡下滑时制动距离过长，技师发现后轮刹车片磨损严重。更换零件后调整钢索松紧，并检查轮胎气压和链条润滑。", "单车下坡刹不住怎么办"),
        ("天文社本周六在郊外观测流星雨。露营地要远离城市光污染，用三脚架固定相机，设置长时间曝光，拍摄夜空和银河。", "哪里适合拍星星"),
    ],
    [
        ("附近学校为孩子组织管弦乐排练，音乐老师要求小提琴手先校准琴弦，再与钢琴伴奏练习节奏，演奏前记得带上乐谱和松香。", "儿童乐团如何练琴"),
        ("在手机丢失后立即联系运营商挂失电话卡，随后在营业厅凭本人身份证补办同一号码。新卡激活后原来的卡自动失效。", "遗失电话怎样找回原手机号"),
        ("冷藏面团取出后先回温发酵，烤箱预热至两百度。烘焙师建议在面包入炉时喷少许水，观察外皮颜色再决定何时取出。", "吐司需要多高的温度烤熟"),
    ],
    [
        ("医生安排周五下午进行口腔检查，后槽牙的蛀洞需要补牙。诊所提醒就诊时携带社保卡，治疗结束后两小时内尽量避免咀嚼硬物。", "什么时候去看牙医"),
        ("雨季沿山路徒步要准备登山鞋、雨衣、背包和足够饮用水。领队发出雷电警报后，所有人应离开山脊，在安全地带集合。", "爬山防雨装备有哪些"),
        ("木工师傅为书房定制了一组橡木书架。先量墙面宽度，再确定隔板间距，组装结束后用膨胀螺栓固定柜体，避免倾倒。", "装书的柜子怎样靠墙加固"),
    ],
    [
        ("图书馆的读者证到期后可以在服务台办理延期，借出的书籍到期前三天可在网上续借。有人预约的馆藏需要按原定时间返还。", "借来的书能不能晚点还"),
        ("车辆连续停放后发动机无法启动，修理厂检测发现蓄电池电压过低。使用搭电线时必须分清正负极，恢复供电后再检查发电机。", "汽车没电打不着火怎么处理"),
        ("宠物医院建议幼猫满两个月后按时接种疫苗，接种前需测量体温并确认食欲正常。第一次免疫完成后，要按医嘱安排加强针。", "小猫多大可以打预防针"),
    ],
    [
        ("住房租赁协议月底到期，租客希望继续居住，需要提前联系房东协商租金和押金。双方签好续约合同后再办理居住登记。", "租的公寓怎样续住"),
        ("咖啡师将豆子磨成中等粗细的粉末，先用少量热水浸润滤纸，再分段注水。手冲时控制温度和萃取时长可以减轻苦味。", "如何冲泡咖啡才不苦"),
        ("国际航班起飞前请按要求办理值机和行李托运。乘客在机场通过安全检查后，核对登机牌上的航站楼、登机口以及登机时间。", "去国外坐飞机如何交运行李"),
    ],
]
NEUTRAL = (
    "会上先回顾了上期工作，逐项核对记录，再由小组成员轮流介绍最近进展。有关事项留待下次讨论。",
    "本次沟通采用书面记录方式，附表按原有编号排列。各部门在周末之前确认负责人的名单与安排。",
    "第一阶段的工作已经完成，后续进度将由负责人汇总。遇到情况变化时请及时通知其他参与人员。",
    "此前收到的建议进行了归类，内容相似的部分只保留一份。其余意见仍按提交顺序登记，方便核对。",
    "讨论结束后大家再次确认下一阶段的计划，记录员补充说明了若干细节。暂未形成结论的事项另行处理。",
    "各小组分别说明准备情况，会议纪要整理完毕后会发给与会人员。下周的例会沿用本周相同流程。",
    "为保证各处记录一致，这一轮仍使用原来的表格。补充内容由两位同事分别检查，避免遗漏重要信息。",
    "文末留有备注栏，如有新的情况请在该处注明。记录内容以汇总时的最后一次更新为准，原件留存。",
)
NEGATIVES = ["海豚怎样与同伴交流", "火山岩浆喷发的成因", "量子物理中的波粒二象性",
             "古代货币的收藏价值", "人体血型遗传规律", "国际象棋的开局定式"]


def corpus(folder, rotation):
    queries = []
    for i, topics in enumerate(TOPICS):
        name = f"r{i}.md"
        rows = [NEUTRAL[(i+j) % len(NEUTRAL)] for j in range(35)]
        for j, (group, pos) in enumerate((("start", i % 4), ("middle", 13+i % 5), ("end", 27+i % 6))):
            paragraph, query = topics[(j+rotation) % 3]
            rows[pos] = paragraph
            queries.append((group, query, "", name))
        body = "\n".join(rows)
        assert 1450 < len(body) <= 2048 and all(q not in body for _, q in topics)
        (folder/name).write_text(body, encoding="utf-8")
    return queries + [("negative", q, "", None) for q in NEGATIVES]


def prose_corpus(folder, articles, negatives):
    queries = []
    for i, (targets, body) in enumerate(articles):
        name = f"r{i}.md"
        offsets = [body.index(anchor) for _, anchor in targets]
        if not (len(body)<=2048 and offsets[0]<100 and 400<=offsets[1]<=600 and offsets[2]>700):
            raise ValueError("Unexpected passage locations")
        if any(query in body for query,_ in targets):
            raise ValueError("Literal query in prose")
        (folder/name).write_text(body,encoding="utf-8")
        for group,(query,_) in zip(("start","middle","end"),targets,strict=True):
            queries.append((group,query,"",name))
    return queries + [("negative",q,"",None) for q in negatives]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--models", required=True, type=Path)
    parser.add_argument("--indexd", type=Path, default=benchmark.DESKTOP/"tandem-indexd")
    parser.add_argument("--worker", type=Path, default=benchmark.DESKTOP/"tools/semantic-worker")
    parser.add_argument("--before", type=Path, help="Previous worker. Defaults to the current one with --before-indexd")
    parser.add_argument("--before-indexd", type=Path, help="Optional earlier service for the same corpus")
    modes=parser.add_mutually_exclusive_group()
    modes.add_argument("--rotations", type=int, choices=(1,2,3), default=3)
    modes.add_argument("--prose", action="store_true", help="Independent prose and queries, one pass")
    args = parser.parse_args()
    args.indexd, args.models = args.indexd.resolve(), args.models.resolve()
    args.smoke, args.rounds = False, 1
    hashes = benchmark.fingerprints(args.models)
    if hashes != {"text/model.onnx": bge_zh.ONNX_SHA256, "text/vocab.txt": bge_zh.VOCAB_SHA256}:
        parser.error("Use the pinned text-only BGE model from bge_zh.py")
    count, negatives, label = len(TOPICS), len(NEGATIVES), "tandem-long-zh-v1"
    if args.prose:
        import long_prose
        args.rotations=1
        count, negatives, label = len(long_prose.ARTICLES),len(long_prose.NEGATIVES),"tandem-prose-zh-v1"
    results = dict(dataset=label, documents=count, distinct_queries=count*3,
                   distinct_negatives=negatives, rotations=args.rotations, model_sha256=hashes)
    workers = [("before", args.before or (args.worker if args.before_indexd else None),
                args.before_indexd or args.indexd), ("current", args.worker, args.indexd)]
    for name, path, indexd in workers:
        if not path:
            continue
        args.worker, args.indexd = path.resolve(), indexd.resolve()
        runs = []
        for rotation in range(args.rotations):
            with tempfile.TemporaryDirectory(prefix="td-doc-") as tmp:
                root = Path(tmp).resolve()
                folder = root/"corpus"
                folder.mkdir()
                queries = (prose_corpus(folder,long_prose.ARTICLES,long_prose.NEGATIVES)
                           if args.prose else corpus(folder, rotation))
                runs.append(benchmark.run(root/name, folder, queries, args, args.models,
                                          expected={"doc":count}))
        ranks = {group: [rank for run in runs for rank in run["rankings"][group]["ranks"]]
                 for group in ("start","middle","end")}
        results[name] = dict(worker_sha256=hashlib.sha256(args.worker.read_bytes()).hexdigest(),
                             indexd_sha256=hashlib.sha256(args.indexd.read_bytes()).hexdigest(),
                             correct_at_1={k: v.count(1) for k,v in ranks.items()},
                             correct_at_3={k: sum(bool(x and x<=3) for x in v) for k,v in ranks.items()},
                             negatives_with_hits=sum(r["negative_controls"]["any_hit"] for r in runs),
                             runs=runs)
    print(json.dumps(results, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
