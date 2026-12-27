//! Run with --aci-register once. The manager starts a fresh process for each request.
use aci_sdk::{Invocation, Provider, public_error};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

fn count_words(call: Invocation) -> Result<Value> {
    ensure!(
        call.action == "count_words",
        public_error("Unknown action. Use 'count_words'.")
    );
    let text = call.args["text"]
        .as_str()
        .ok_or_else(|| public_error("Provide a string for 'text'."))?;
    Ok(json!({"words": text.split_whitespace().count()}))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let manifest = serde_json::from_value(json!({
        "id": "org.example.Statistics",
        "name": "文本统计",
        "description": "Count the words in a text.",
        "entities": [{
            "id": "Statistics",
            "schema": {
                "type": "object",
                "properties": {"words": {"type":"integer", "title":"单词数"}},
                "required": ["words"],
                "additionalProperties": false
            }
        }],
        "actions": [{
            "id": "count_words",
            "name": "统计单词数量",
            "description": "以空白字符分隔单词，统计输入文本中的单词数量。",
            "input": {
                "type": "object",
                "properties": {"text": {"title": "文本", "type": "string"}},
                "required": ["text"],
                "additionalProperties": false
            },
            "output": {"$ref": "Statistics"}
        }]
    }))?;
    Provider::new(manifest, count_words).cli().await
}
