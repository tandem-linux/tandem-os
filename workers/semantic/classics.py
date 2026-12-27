#!/usr/bin/env python3
"""Offline held-out retrieval study. Requires a separately supplied, pinned public text."""
import argparse
import hashlib
import json
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import benchmark
import bge_zh

CORPUS_SHA256 = "bc336a3839706377892719db44c48a09794a493190535a42bf1c7d4c4233e96c"
QUERY_SHA256 = "d12705116b30ff5a5ae687b789df2d91477b6213e957b4e7f47349d3928d6591"

# One modern Chinese paraphrase for each third of each chapter. Identifiers
# mark the intended source passage, never part of the query or a filename.
QUESTIONS = [
    (("有朋自远方来","老朋友远道来访为何让人高兴"),("温、良、恭、俭、让","老师靠哪五种品德了解各国政事"),("患不知人","比别人不了解自己更该忧虑什么")),
    (("北辰","用北极星和群星来比喻道德政治"),("学而不思","只读书却从不思考会有什么后果"),("见义不为","面对正义的事情却不行动是缺乏勇气")),
    (("八佾舞于庭","季家在院里安排超越身份的舞队"),("入太庙","进入宗庙每件事都请教是否合乎礼节"),("临丧不哀","参加丧礼却没有悲伤令人失望")),
    (("里仁为美","选住处应该考虑邻里有没有仁德"),("放于利而行","做事只想得到好处会招来怨恨"),("德不孤","有德行的人总会有志同道合的邻居")),
    (("缧绁","孔子为何把女儿嫁给坐过牢的人"),("不耻下问","孔文子好学也愿意请教地位低的人"),("十室之邑","小村里有忠诚的人却未必像老师那样爱读书")),
    (("雍也可使南面","冉雍能不能坐到治理国家的位置"),("澹台灭明","谁走路从不抄小道也不为私事上门"),("己欲立而立人","自己希望成功也要扶持他人实现心愿")),
    (("述而不作","孔子自称传述古人学问而没有创作"),("三人行","同行几个人当中总有值得学习的人"),("君子坦荡荡","君子的开阔胸怀与小人时常忧愁的对比")),
    (("三以天下让","泰伯多次让出王位的德行"),("骄且吝","才华堪比周公却骄傲吝啬会怎样"),("尽力乎沟洫","大禹住得简单却用心修整水道")),
    (("达巷党人","乡里称赞孔子学问广博却没有专门名声"),("居九夷","君子居住在偏远地方还会嫌简陋吗"),("唐棣之华","用花朵和遥远的居所谈论思念")),
    (("孔子于乡党","老师在家乡和朝廷说话的态度有何差别"),("唯酒无量","饮酒虽没有固定限量也要保持清醒"),("山梁雌雉","山坡上的母野鸡起飞前做了什么")),
    (("先进于礼乐","如何评价先学礼乐的人和后学礼乐的人"),("闻斯行诸","子路和冉有问听到就做为何得到不同回答"),("唯赤则非邦","公西赤说的宗庙礼仪算不算国家事务")),
    (("克己复礼","颜渊请教怎样约束自己恢复礼节"),("君君，臣臣","君臣父子各自遵守本分的政治主张"),("以文会友","通过学问结交朋友再靠友谊培养仁德")),
    (("先之，劳之","子路请教政事时得到带头做事的建议"),("一言而兴邦","一句话能让国家兴盛也能让国家衰亡吗"),("以不教民战","派未经训练的百姓去作战有何危害")),
    (("宪问耻","国家无道还拿着俸禄算不算可耻"),("不敢不告","退任大夫为何仍要向国君报告变故"),("欲速成者","和长辈并肩走的少年只想尽快出头")),
    (("军旅之事","卫灵公询问军阵时孔子如何作答"),("君子求诸己","君子对自己提要求而小人责备别人"),("师冕出","如何给看不见的乐师介绍身边的人")),
    (("季氏将伐","季家准备攻打颛臾时弟子有何责任"),("三愆","陪君子交谈会犯哪三类错误"),("夫人自称","诸侯妻子对自己和别国人的称谓")),
    (("归孔子豚","送小猪想见夫子的人在途中与他相遇"),("色厉而内荏","表面强硬内心怯弱的人被比作盗贼"),("年四十","到了四十岁仍然被讨厌还有希望吗")),
    (("比干谏而死","商朝末年进谏而死的仁人是谁"),("以杖荷蓧","子路落在后面遇见扛农具的老人"),("周有八士","周朝八位贤士的姓名")),
    (("见危致命","读书人面临危险与利益应持什么态度"),("孟庄子之孝","曾子怎样评价孟庄子侍奉父母的表现"),("其生也荣","子贡怎样描述老师生时的荣耀与死后的哀伤")),
    (("天之历数","尧把天命传授给舜时怎样告诫他"),("何谓五美","施惠不浪费有威严却不凶猛的五种美德"),("不知言","不懂辨别言辞为什么无法了解别人")),
]

NEAR = ["孟子的母亲为何三次迁居", "庄子梦见自己化成蝴蝶的经过", "荀子用什么比喻劝人不断积累",
        "项羽鸿门宴上谁举剑起舞", "桃花源中渔夫怎样找到洞口", "秦始皇统一货币时使用的形制",
        "诸葛亮出师前如何劝谏后主", "老子骑青牛出关去了哪里", "屈原在哪条江里投水",
        "荆轲刺秦王用什么藏匕首", "苏轼在赤壁夜游时听到了什么", "陶渊明采菊时看见哪座山",
        "韩信少年时受辱钻过谁的胯下", "李白送孟浩然去的城市", "西施浣纱的河流在哪里"]
FAR = ["月球车怎样给电池充电", "查找汽车空调制冷故障", "双层玻璃窗的隔音效果", "飞机跨越时区怎么调手表",
       "制作牛角面包需要几次折叠", "计算机内存条的插槽规格", "珊瑚白化与海水升温有什么关系",
       "火星土壤里有没有水冰", "打印机卡纸如何处理", "冰箱冷冻室结霜原因", "室内足球比赛换人规则",
       "高铁退票要扣多少手续费", "咖啡研磨度影响萃取的原因", "钢琴踏板的延音效果", "风机叶片结冰怎么维护"]


def study(folder, source):
    if hashlib.sha256(source).hexdigest()!=CORPUS_SHA256:
        raise ValueError("Unexpected lunyu.json version")
    cases = []
    for i,(item, group) in enumerate(zip(json.loads(source),QUESTIONS,strict=True)):
        body = "\n".join(item["paragraphs"])
        name = f"c{i:02d}.md"
        if len(body.encode("utf-16-le")) > 4096:
            raise ValueError("Chapter exceeds indexd model input")
        (folder/name).write_text(body,encoding="utf-8")
        for j,(anchor,prompt) in enumerate(group):
            if not j*len(body)/3 <= body.index(anchor) < (j+1)*len(body)/3 or prompt in body:
                raise ValueError(f"Check test annotation in chapter {i+1} at {anchor}")
            cases.append((("start","middle","end")[j],prompt,"",name))
    cases.extend(("negative",q,"",None) for q in NEAR+FAR)
    return cases


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus",required=True,type=Path)
    parser.add_argument("--models",required=True,type=Path)
    parser.add_argument("--indexd",type=Path,default=benchmark.DESKTOP/"tandem-indexd")
    parser.add_argument("--worker",type=Path,default=benchmark.DESKTOP/"tools/semantic-worker")
    parser.add_argument("--original",type=Path,nargs=2,metavar=("INDEXD","WORKER"))
    parser.add_argument("--preview",type=Path,nargs=2,metavar=("INDEXD","WORKER"))
    parser.add_argument("--label",choices=("current","candidate"),default="current",
                        help="Name for the --indexd and --worker pair in the output")
    args=parser.parse_args()
    args.smoke,args.rounds=False,1
    models=args.models.resolve()
    hashes=benchmark.fingerprints(models)
    if hashes!={"text/model.onnx":bge_zh.ONNX_SHA256,"text/vocab.txt":bge_zh.VOCAB_SHA256}:
        parser.error("Use pinned BGE weights and vocabulary")
    report=dict(dataset="lunyu-zh-v1",source_sha256=CORPUS_SHA256,model_sha256=hashes,
                positive=3*len(QUESTIONS),near=len(NEAR),far=len(FAR))
    with tempfile.TemporaryDirectory(prefix="td-heldout-") as tmp:
        root=Path(tmp)
        folder=root/"corpus"
        folder.mkdir()
        with args.corpus.open("rb") as src:
            queries=study(folder,src.read(74799+1))
        report["query_sha256"]=hashlib.sha256(json.dumps(queries,ensure_ascii=False).encode()).hexdigest()
        if report["query_sha256"] != QUERY_SHA256:
            raise ValueError("Changed questions or labels require a new dataset version")
        for tag,pair in (("original",args.original),("preview",args.preview),(args.label,(args.indexd,args.worker))):
            if not pair:
                continue
            args.indexd,args.worker = (p.resolve() for p in pair)
            result=benchmark.run(root/tag,folder,queries,args,models,expected={"doc":len(QUESTIONS)})
            negatives=result["negative_controls"]
            split=len(NEAR)
            negatives["near_hits"]=sum(bool(n) for n in negatives["result_counts"][:split])
            negatives["far_hits"]=sum(bool(n) for n in negatives["result_counts"][split:])
            result.update(indexd_sha256=hashlib.sha256(args.indexd.read_bytes()).hexdigest(),
                          worker_sha256=hashlib.sha256(args.worker.read_bytes()).hexdigest())
            report[tag]=result
    print(json.dumps(report,indent=2,ensure_ascii=False))


if __name__=="__main__":
    main()
