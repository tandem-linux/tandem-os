"""Example resident provider. Group the supplied lines without files or network."""
import asyncio

from tandem_aci import PublicError, Session

APP = "org.example.LineGroups"
STRINGS = {"type": "array", "items": {"type": "string"}}
GROUP = {
    "type": "object", "properties": {"label": {"type": "string"}, "items": STRINGS},
    "required": ["label", "items"], "additionalProperties": False,
}
MANIFEST = {
    "id": APP, "name": "文本分组", "description": "将输入的带标签文本按首次出现顺序归组。",
    "actions": [{
        "id": "group", "name": "按标签分组", "version": 1, "effect": "read", "scope": "global",
        "input": {
            "type": "object", "required": ["lines"], "additionalProperties": False,
            "properties": {"lines": STRINGS, "separator": {"type": "string", "default": "："}},
        },
        "output": {"type": "array", "items": GROUP},
    }],
}


async def group(request):
    args = request["args"]
    separator = args["separator"]  # The manager applies the declared default.
    if not separator or len(separator) > 8 or len(args["lines"]) > 1000:
        raise PublicError({"code": "InvalidBatch", "hint": "请使用 1 到 8 个字符的分隔符，每批至多 1000 行。"})
    groups = {}
    for index, line in enumerate(args["lines"], 1):
        label, marker, item = line.partition(separator)
        if not marker or not label.strip() or not item.strip():
            raise PublicError({"code": "MissingLabelOrItem", "line": index})
        groups.setdefault(label.strip(), []).append(item.strip())
    return [{"label": label, "items": items} for label, items in groups.items()]


async def main():
    async with Session() as app:
        await app.register(MANIFEST, group)
        await app.closed.wait()


if __name__ == "__main__":
    asyncio.run(main())
