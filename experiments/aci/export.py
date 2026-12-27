"""Prepare the offline architecture reader and illustrative MCP catalog."""
from pathlib import Path
import json

here=Path(__file__).resolve().parent
manifest=json.loads((here/"app-functions.json").read_text())
report=json.loads((here/"report.json").read_text())
tools=[]
for provider in manifest["providers"]:
    for row in provider["functions"]:
        tools.append(dict(name="tandem."+provider["appId"]+"."+row["id"],
            description=row["description"],inputSchema=row["inputSchema"],
            outputSchema=row["outputSchema"]))
assert [t["name"] for t in tools]==["tandem."+r["id"] for r in report["calls"]]
(here/"mcp-catalog.example.json").write_text(json.dumps({"tools":tools},ensure_ascii=False,indent=2)+"\n")
def data(o):
    return json.dumps(o,ensure_ascii=False).replace("<","\\u003c")
page=(here/"reader.template").read_text().replace("__REPORT__",data(report)).replace("__TOOLS__",data(tools))
(here/"tandem-ACI.html").write_text(page)
