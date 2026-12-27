"""Bounded JSON plans and input preparation for ACI v1, without an expression VM."""
import hashlib
import json
import re

from tandem_aci import LIMIT


class PlanError(ValueError):
    """Only fixed error categories are exposed to an application's log."""


def require(ok, code="InvalidPlan"):
    if not ok:
        raise PlanError(code)


def encode(obj):
    try:
        return json.dumps(obj, ensure_ascii=False, allow_nan=False, sort_keys=True,
                          separators=(",", ":")).encode()
    except (ValueError, TypeError, RecursionError):
        raise PlanError("InvalidJSON") from None


def snapshot(obj):
    blob = encode(obj)
    require(len(blob) <= LIMIT, "TooLarge")
    return json.loads(blob)


def identifier(text):
    return isinstance(text, str) and re.fullmatch(r"[\w.-]{1,128}", text, re.ASCII)


def _expression(value, refs, depth=0):
    require(depth < 32)
    if isinstance(value, dict):
        if "$from" in value:
            path = value.get("path", [])
            require(value.keys() <= {"$from", "path"} and identifier(value["$from"])
                    and value["$from"] in refs and isinstance(path, list) and len(path) <= 32)
            require(all(isinstance(k, str) or (type(k) is int and k >= 0) for k in path))
            return True
        value = list(value.values())
    if isinstance(value, list):
        # Visit every item, including those after the first reference.
        has_reference = False
        for item in value:
            has_reference |= _expression(item, refs, depth + 1)
        return has_reference
    return False


def _action(action, extra):
    core = {"app", "action", "version", "effect", "args"}
    require(isinstance(action, dict) and core <= action.keys()
            <= core | {"instance", "timeout_ms", "signature"} | extra)
    require(identifier(action["app"]) and identifier(action["action"])
            and type(action["version"]) is int and action["version"] >= 1
            and action["effect"] in ("read", "write") and isinstance(action["args"], dict))
    duration = action.get("timeout_ms", 15000)
    require(type(duration) is int and 1 <= duration <= 20000)
    if "instance" in action:
        require(identifier(action["instance"]))
    if "signature" in action:
        require(isinstance(action["signature"], str)
                and re.fullmatch("[0-9a-f]{64}", action["signature"]))


def validate(plan):
    require(isinstance(plan, dict) and plan.keys() == {"version", "steps"}
            and type(plan["version"]) is int and plan["version"] == 1
            and isinstance(plan["steps"], list) and 1 <= len(plan["steps"]) <= 64)
    refs = {"input"}
    for step in plan["steps"]:
        _action(step, {"id", "when", "compensate"})
        require(identifier(step.get("id")) and step["id"] not in refs)
        _expression(step["args"], refs)
        if "when" in step:
            when = step["when"]
            require(isinstance(when, dict) and when.keys() == {"left", "op", "right"}
                    and when["op"] in ("eq", "ne"))
            _expression(when, refs)
        if "compensate" in step:
            undo = step["compensate"]
            _action(undo, {"expect"})
            test = undo.get("expect")
            require(isinstance(test, dict) and test.keys() == {"path", "equals"})
            _expression({"$from": "result", "path": test["path"]}, {"result"})
            # An undo must refer to its own receipt, on the same app and instance.
            require(undo["effect"] == step["effect"] == "write"
                    and undo["app"] == step["app"] and undo["action"] != step["action"]
                    and undo.get("instance") == step.get("instance")
                    and _expression(undo["args"], {step["id"]}))
        refs.add(step["id"])


def resolve(template, values):
    """Insert selected JSON values as data. Never interpret fields within a result."""
    remaining = LIMIT

    def visit(node):
        nonlocal remaining
        if isinstance(node, list):
            return [visit(v) for v in node]
        if not isinstance(node, dict):
            return node
        if "$from" not in node:
            return {k: visit(v) for k, v in node.items()}
        source = node["$from"]
        require(source in values, "MissingResult")
        selected = values[source]
        for key in node.get("path", []):
            require((isinstance(selected, dict) and isinstance(key, str) and key in selected)
                    or (isinstance(selected, list) and type(key) is int and 0 <= key < len(selected)),
                    "MissingField")
            selected = selected[key]
        remaining -= len(encode(selected))
        require(remaining >= 0, "TooLarge")
        return selected

    return snapshot(visit(template))


def signature(detail):
    """Host-side contract fingerprint. This is independent of registration lifetime."""
    fields = ("app_id", "action_id", "version", "effect", "scope", "input", "output")
    return hashlib.sha256(encode({k: detail[k] for k in fields})).hexdigest()


def target(action, detail):
    app, method = action["app"], action["action"]
    instance = action.get("instance")
    revision = None
    if instance is not None:
        revision = next((item["revision"] for item in detail.get("instances", [])
                         if item["id"] == instance), None)
        require(revision is not None, "UnknownInstance")
    fingerprint = signature(detail)
    require(detail["app_id"] == app and detail["action_id"] == method
            and action["version"] == detail["version"] and action["effect"] == detail["effect"]
            and detail["scope"] == ("global" if instance is None else "instance")
            and action.get("signature", fingerprint) == fingerprint, "ContractChanged")
    return {"app": app, "action": method, "version": detail["version"], "effect": detail["effect"],
            "generation": detail["generation"], "signature": fingerprint,
            "instance": instance, "revision": revision}


def checked(value, schema, *, defaults=False):
    """Validate before approval. The manager still validates every request and reply."""
    value = snapshot(value)
    remaining = LIMIT - len(encode(value))

    def visit(obj, contract):
        nonlocal remaining
        kind = contract["type"]
        if kind == "object":
            props = contract["properties"]
            require(isinstance(obj, dict) and set(contract["required"]) <= obj.keys() <= props.keys(),
                    "WrongFields")
            if defaults:
                for name, child in props.items():
                    if "default" in child and name not in obj:
                        raw = encode(child["default"])
                        remaining -= len(raw) + len(encode(name)) + 2
                        require(remaining >= 0, "TooLarge")
                        obj[name] = json.loads(raw)
            for name, item in obj.items():
                visit(item, props[name])
        elif kind == "array":
            require(isinstance(obj, list), "ExpectedArray")
            for item in obj:
                visit(item, contract["items"])
        elif kind in ("integer", "number"):
            require(type(obj) is int and -(2**63) <= obj < 2**64
                    or kind == "number" and type(obj) is float, "InvalidNumber")
            require(contract.get("minimum", obj) <= obj <= contract.get("maximum", obj), "OutOfRange")
        else:
            require(type(obj) is {"null": type(None), "string": str, "boolean": bool}.get(kind),
                    "InvalidType")
            if "enum" in contract:
                require(obj in contract["enum"], "InvalidOption")

    visit(value, schema)
    return value
