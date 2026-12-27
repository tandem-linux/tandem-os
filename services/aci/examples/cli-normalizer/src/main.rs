//! Run with --aci-serve to expose a live whitespace normalization action.
use aci_sdk::{Invocation, Provider, public_error};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

fn normalize(call: Invocation) -> Result<Value> {
    ensure!(
        call.action == "normalize",
        public_error("Unknown action. Use 'normalize'.")
    );
    let text = call.args["text"]
        .as_str()
        .ok_or_else(|| public_error("Provide a string for 'text'."))?;
    Ok(json!(text.split_whitespace().collect::<Vec<_>>().join(" ")))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let manifest = serde_json::from_value(json!({
        "id": "org.example.Normalizer",
        "name": "文本清洗",
        "description": "Normalize whitespace in text.",
        "actions": [{
            "id": "normalize",
            "name": "清理空格",
            "description": "删除首尾空白，将连续空白替换为一个空格。",
            "input": {
                "type": "object",
                "properties": {"text": {"title": "文本", "type": "string"}},
                "required": ["text"],
                "additionalProperties": false
            },
            "output": {"type": "string"}
        }]
    }))?;
    Provider::new(manifest, normalize).cli().await
}
