"""Read-only demonstration. Supply an existing authorized local Session."""
from workflow import Workflow

NORMALIZE_GROUP = {
    "version": 1,
    "steps": [
        {"id": "clean", "app": "org.example.Normalizer", "action": "normalize",
         "effect": "read", "version": 1, "args": {"text": {"$from": "input", "path": ["line"]}}},
        {"id": "groups", "app": "org.example.LineGroups", "action": "group",
         "effect": "read", "version": 1, "args": {"lines": [{"$from": "clean"}]},
         "when": {"left": {"$from": "clean"}, "op": "ne", "right": ""}},
    ],
}


async def run(session, directory, key, line):
    """Return only in memory. Reject unexpected effects and fail closed on errors."""
    with Workflow(session, NORMALIZE_GROUP, {"line": line}, directory, key) as flow:
        while flow.status == "ready":
            await flow.advance()
        if flow.status != "completed":
            raise RuntimeError("Could not group the supplied text")
        return flow.outputs.get("groups", [])
