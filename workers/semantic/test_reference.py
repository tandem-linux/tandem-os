#!/usr/bin/env python3
"""Exercise reference-image ranking and text filtering on a private v2 index."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import socket
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parents[1] / "services/indexd"))
from test_visual import picture
from service_test import Client, DEFAULT, running


def image_version(path):
    st = path.stat()
    return f"{st.st_dev}:{st.st_ino}:{st.st_size}:{st.st_mtime_ns}:{st.st_ctime_ns}"


def fixture(root):
    # The two grants below share neither config nor cache. Both can use the
    # same synthetic corpus and two explicitly chosen, out-of-scope images.
    rng = random.Random(2536)
    red, blue = (226, 33, 32), (36, 94, 227)
    tree = root / "Work"
    for name in ("Draft", "Drafts"):
        (tree / name).mkdir(parents=True)
    for n, palette in enumerate(((red, blue), (blue, red)), 1):
        ref = root / f"reference-{n}.png"
        picture(ref, palette, lambda x, y: x >= .46, rng)
        (tree / "Draft" / f"白崖海岸{n}.png").write_bytes(ref.read_bytes())
    # A perfect visual match cannot override the word or directory filter.
    for relative in ("Draft/山间风景.png", "Drafts/白崖海岸1.png"):
        (tree / relative).write_bytes((root / "reference-1.png").read_bytes())
    (tree / "Draft/白崖海岸.txt").write_text("帆船摄影计划", encoding="utf-8")


def check(binary, root, variant):
    tree = root / "Work"
    scope = tree / "Draft"
    first, second = "Draft/白崖海岸1.png", "Draft/白崖海岸2.png"
    sibling, unrelated = "Drafts/白崖海岸1.png", "Draft/山间风景.png"
    reference, reverse = (root / f"reference-{i}.png" for i in (1, 2))
    home, cache, config, runtime = (root / variant / d for d in ("home", "cache", "config", "run"))
    for folder in (home, cache, config, runtime):
        folder.mkdir(parents=True, mode=0o700)
    env = dict(HOME=str(home), XDG_CACHE_HOME=str(cache), XDG_CONFIG_HOME=str(config),
               XDG_RUNTIME_DIR=str(runtime), LANG="C.UTF-8", PATH="/usr/bin:/bin")
    qt = Path(os.environ.get("TANDEM_QT_RUNTIME") or binary.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    hello = dict(op="hello", version=2, store=str(cache), config=str(config))
    address = runtime / "index.sock"
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(address))
        address.chmod(0o600)
        listener.listen()
        with running(binary, listener, env), Client(address, hello) as client:
            client.apply(tree)
            client.wait("refreshed")
            assert client.state["grantId"] and client.state["count"] == 7
            if variant=="after":
                assert client.state.get("referenceSearch") is True
            assert not client.state["ocr"] and client.state["modelStatus"] == "本地关键词与图像特征"

            def search(text, image=reference, folder=scope, blocked=False, version=None):
                request = dict(op="search", tag="mixed", query=text, image=str(image), scope=str(folder))
                if version is not None:
                    request["imageVersion"] = version
                elif image and text and client.state.get("referenceSearch"):
                    request["imageVersion"] = image_version(image)
                client.send(request)
                reply = client.wait("results", tag="mixed")
                assert reply["revision"] == client.state["revision"] and bool(reply["error"]) == bool(blocked), reply
                if blocked:
                    assert not reply["entries"], reply
                    if isinstance(blocked, str):
                        assert blocked in reply["error"], reply
                hits = []
                for hit in reply["entries"]:
                    assert hit["kind"] == "photo" and not hit["snippet"], hit
                    hits.append((str(Path(hit["path"]).relative_to(tree)), hit["reason"]))
                return hits

            def paths(rows):
                return [path for path, _ in rows]

            word = "白崖海岸"
            mixed = search(word)
            reordered = search(word, reverse)
            names = search(word + "的照片", image="")
            initials = search("byha")
            visual = search("", reverse)
            checks = {
                "reference_only": paths(visual)[:1] == [second]
                    and sorted(paths(visual)) == sorted([first, second, unrelated]),
                "text_only": sorted(names) == [(first, "文件名"), (second, "文件名")],
                "external_reference_and_filename": mixed == [
                    (first, "文件名 · 按图排序"), (second, "文件名 · 按图排序")],
                "reverse_order_same_matches": paths(reordered) == [second, first],
                "indexed_reference": paths(search(word, tree / second)) == [second, first],
                "pinyin_initials": paths(initials) == [first, second]
                    and all("拼音" in reason for _, reason in initials),
                "same_name_sibling_scope": paths(search(word, folder=tree / "Drafts")) == [sibling],
                "all_scopes": sorted(paths(search(word, folder=""))) == sorted([first, second, sibling]),
                "composition": paths(search("左蓝色右红色的照片")) == [second],
                "unknown_words": not search("城市雪山日出"),
                "no_document_hits": not search(word + "的文稿"),
                "invalid_reference": not search(word, scope / "白崖海岸.txt", blocked=True),
                "scope_outside_grant": not search(word, folder=root, blocked=True),
            }
            client.send(dict(op="pause", value=True))
            client.wait("state", paused=True)
            client.wait("refreshed")
            checks["paused_uses_cached_features"] = paths(search(word)) == [first, second]
            checks["paused_negative"] = not search("城市雪山日出")
            client.send(dict(op="pause", value=False))
            client.wait("state", paused=False)
            client.wait("refreshed")
            checks["resumed"] = paths(search(word, reverse)) == [second, first]
            if variant == "after":
                # Replace our private reference atomically. The old selection
                # must fail closed even though the path is still a valid PNG.
                chosen = root / "chosen.png"
                chosen.write_bytes(reference.read_bytes())
                version = image_version(chosen)
                checks["version_valid"] = paths(search(word, chosen, version=version)) == [first, second]
                replacement = root / "replacement.png"
                replacement.write_bytes(reverse.read_bytes())
                replacement.replace(chosen)
                checks["version_stale"] = not search(word, chosen, blocked="参考图已更改", version=version)
                current = image_version(chosen)
                assert current != version
                checks["version_reselected"] = paths(search(word, chosen, version=current)) == [second, first]
            client.apply("")
            assert not client.state["grantId"]
            checks["revoked"] = not search(word, blocked=True)
    return dict(sha256=hashlib.sha256(binary.read_bytes()).hexdigest(), checks=checks,
                passed=sum(checks.values()), total=len(checks), mixed=mixed, reversed=reordered)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--indexd", "--binary", type=Path, default=DEFAULT)
    parser.add_argument("--before", type=Path, help="Optional earlier v2 service for comparison")
    if not __debug__:
        parser.error("Python assertions required")
    args = parser.parse_args()
    report = dict(dataset="reference-and-words-v1", models=False, ocr=False)
    with tempfile.TemporaryDirectory(prefix="td-reference-", dir="/tmp") as temp:
        root = Path(temp)
        fixture(root)
        if args.before:
            report["before"] = check(args.before.resolve(strict=True), root, "before")
        result = report["after"] = check(args.indexd.resolve(strict=True), root, "after")
    print(json.dumps(report, indent=2, ensure_ascii=False))
    failed = [name for name, ok in result["checks"].items() if not ok]
    if failed:
        raise SystemExit("Failed reference checks: " + ", ".join(failed))


if __name__ == "__main__":
    main()
