"""Translate a chat-completions SSE stream into complete A2UI v0.8 messages."""
import json
import os
from urllib.request import Request, urlopen

INSTRUCTIONS = """
You design interactive Qt desktop windows. Emit ONLY newline-delimited JSON, one A2UI v0.8 message per line.
The user sends a JSON object with prompt, surfaceId, components and data. For an embedded window hostTitle is
also present. For an event, use userAction.surfaceId. Every message must target exactly that surfaceId.
Use ONLY these six components: Column(children.explicitList array of IDs), Text(text.literalString or text.path,
usageHint h2 or body), TextField(label.literalString, text.path, textFieldType shortText), CheckBox(label.literalString,
value.path), Divider({}), Button(child ID for a Text, action {name,context:[{key,value:{path}}]}).
All paths must be absolute; use stable IDs. Use one short Chinese heading and short labels in the user's language.
For a NEW window: immediately send a surfaceUpdate with a Column root and heading, then beginRendering,
then stream added components across subsequent surfaceUpdate messages. Each update only needs changed IDs.
Revise root's ordered explicitList to include new rows as they arrive. Do not wait until the end to begin rendering.
Example start, where X must be replaced by the actual surfaceId:
{"surfaceUpdate":{"surfaceId":"X","components":[{"id":"root","component":{"Column":{"children":{"explicitList":["heading"]}}}},{"id":"heading","component":{"Text":{"text":{"literalString":"旅行预算"},"usageHint":"h2"}}}]}}
{"beginRendering":{"surfaceId":"X","root":"root"}}
{"surfaceUpdate":{"surfaceId":"X","components":[{"id":"hotel","component":{"TextField":{"label":{"literalString":"住宿预算"},"text":{"path":"/hotel"},"textFieldType":"shortText"}}},{"id":"root","component":{"Column":{"children":{"explicitList":["heading","hotel"]}}}}]}}
For EDITS, preserve existing component IDs and bindings. Use the provided components for their current order.
Keep user-entered data in existing fields. For an action, return a valid update acknowledging that event using its context.
No Markdown, code fences, QML, script, HTML or extra prose.
""".strip()


def message_lines(events, surface_id):
    """SSE delta boundaries may split a JSON line anywhere, including inside a string."""
    pending = ""
    count = 0
    finished = False

    def encode(text):
        message = json.loads(text)
        if not isinstance(message, dict) or len(message) != 1:
            raise ValueError("Expected one A2UI operation")
        name, body = next(iter(message.items()))
        if name not in {"surfaceUpdate", "beginRendering", "dataModelUpdate", "deleteSurface"}:
            raise ValueError("Unsupported A2UI operation")
        if not isinstance(body, dict) or body.get("surfaceId") != surface_id:
            raise ValueError("Incorrect target window")
        return json.dumps(message, ensure_ascii=False, separators=(",", ":")).encode() + b"\n"

    for event in events:
        # OpenAI-compatible chat completions put a JSON chunk in each data event.
        if not event.startswith(b"data:"):
            continue
        data = event[5:].strip()
        if data == b"[DONE]":
            finished = True
            break
        if not data:
            continue
        chunk = json.loads(data)
        if "error" in chunk:
            raise ValueError("Model stream returned an error")
        for choice in chunk.get("choices", [])[:1]:
            finish = choice.get("finish_reason")
            if finish:
                if finish != "stop":
                    raise ValueError("Model stream ended prematurely")
                finished = True
            delta = choice.get("delta", {}).get("content")
            if not isinstance(delta, str):
                continue
            count += len(delta.encode())
            if count > 1_048_576:
                raise ValueError("Response exceeded 1 MiB")
            pending += delta
            while "\n" in pending:
                line, pending = pending.split("\n", 1)
                if line.strip():
                    yield encode(line)
    if not finished:
        raise ValueError("Interrupted model stream")
    if pending.strip():
        yield encode(pending)


def generate(url, model, request):
    surface_id = request.get("surfaceId") or request.get("userAction", {}).get("surfaceId")
    payload = {"model": model, "stream": True, "messages": [
        {"role": "system", "content": INSTRUCTIONS},
        {"role": "user", "content": json.dumps(request, ensure_ascii=False)}
    ]}
    headers = {"Content-Type": "application/json", "Accept": "text/event-stream"}
    token = os.environ.get("TANDEM_MODEL_API_KEY") or os.environ.get("ARGENT_MODEL_API_KEY")
    if token:
        headers["Authorization"] = "Bearer " + token
    upstream = Request(url, method="POST", data=json.dumps(payload).encode(), headers=headers)
    with urlopen(upstream, timeout=45) as response:
        yield from message_lines(response, surface_id)
