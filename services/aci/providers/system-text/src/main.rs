//! On-demand ACI provider for atomic text manipulation and JSON field extraction.
use aci_sdk::{Invocation, Manifest, Provider, public_error};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

fn manifest() -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_value(json!({
        "id": "org.tandem.Text",
        "name": "文本与数据",
        "description": "Trim, replace and split text or extract JSON fields.",
        "entities": [
            {
                "id": "TextResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string", "title": "处理后文本"},
                        "length": {"type": "integer", "title": "字符长度", "minimum": 0}
                    },
                    "required": ["text", "length"],
                    "additionalProperties": false
                }
            },
            {
                "id": "ReplaceResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string", "title": "替换后文本"},
                        "count": {"type": "integer", "title": "替换次数", "minimum": 0}
                    },
                    "required": ["text", "count"],
                    "additionalProperties": false
                }
            },
            {
                "id": "SplitResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "count": {"type": "integer", "title": "分段数量", "minimum": 0},
                        "first": {"type": "string", "title": "第一段文本"},
                        "items": {
                            "type": "array",
                            "items": {"type": "string"}
                        }
                    },
                    "required": ["count", "first", "items"],
                    "additionalProperties": false
                }
            },
            {
                "id": "ExtractResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "value": {"type": "string", "title": "提取值"},
                        "found": {"type": "boolean", "title": "是否命中"}
                    },
                    "required": ["value", "found"],
                    "additionalProperties": false
                }
            }
        ],
        "actions": [
            {
                "id": "trim_text",
                "name": "去除首尾空白",
                "description": "去除输入文本首尾的空格与换行符，返回清洗后的文本及字符长度。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string", "title": "输入文本", "default": ""}
                    },
                    "required": ["text"],
                    "additionalProperties": false
                },
                "output": {"$ref": "TextResult"}
            },
            {
                "id": "replace_text",
                "name": "替换文本",
                "description": "将输入文本中所有匹配子串替换为目标内容，返回替换后文本及替换次数。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string", "title": "输入文本", "default": ""},
                        "from": {"type": "string", "title": "查找内容"},
                        "to": {"type": "string", "title": "替换为", "default": ""}
                    },
                    "required": ["text", "from", "to"],
                    "additionalProperties": false
                },
                "output": {"$ref": "ReplaceResult"}
            },
            {
                "id": "split_text",
                "name": "分割文本",
                "description": "按分隔符拆分文本为字符串数组（分隔符留空表示按行拆分），并返回第一段内容。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string", "title": "输入文本", "default": ""},
                        "delimiter": {"type": "string", "title": "分隔符（留空按行）", "default": "\n"}
                    },
                    "required": ["text", "delimiter"],
                    "additionalProperties": false
                },
                "output": {"$ref": "SplitResult"}
            },
            {
                "id": "extract_field",
                "name": "提取 JSON 字段",
                "description": "按点分路径（支持数组数字下标，如 windows.0.window_id）从 JSON 文本中提取单个字段值。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {
                        "json_text": {"type": "string", "title": "JSON 文本", "default": "{}"},
                        "path": {"type": "string", "title": "字段路径", "default": ""}
                    },
                    "required": ["json_text", "path"],
                    "additionalProperties": false
                },
                "output": {"$ref": "ExtractResult"}
            }
        ]
    }))?;
    manifest.validate()?;
    Ok(manifest)
}

fn trim_text(input: &str) -> Value {
    let trimmed = input.trim();
    json!({
        "text": trimmed,
        "length": trimmed.chars().count()
    })
}

fn replace_text(input: &str, from: &str, to: &str) -> Result<Value> {
    ensure!(
        !from.is_empty(),
        public_error("The 'from' field is empty. Enter the text you want to replace.")
    );
    let count = input.matches(from).count();
    let replaced = input.replace(from, to);
    Ok(json!({
        "text": replaced,
        "count": count
    }))
}

fn split_text(input: &str, delimiter: &str) -> Value {
    let items: Vec<String> = if delimiter.is_empty() {
        input.lines().map(str::to_owned).collect()
    } else {
        input.split(delimiter).map(str::to_owned).collect()
    };
    let first = items.first().cloned().unwrap_or_default();
    json!({
        "count": items.len(),
        "first": first,
        "items": items
    })
}

fn lookup_path<'a>(root: &'a Value, raw_path: &str) -> Option<&'a Value> {
    let path = raw_path
        .trim()
        .trim_start_matches('$')
        .trim_start_matches('.');
    if path.is_empty() {
        return Some(root);
    }
    let mut current = root;
    for part in path.split('.') {
        if part.is_empty() {
            continue;
        }
        current = match current {
            Value::Object(map) => map.get(part)?,
            Value::Array(arr) => arr.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

fn extract_field(json_text: &str, path: &str) -> Result<Value> {
    let parsed: Value = serde_json::from_str(json_text).map_err(|e| {
        public_error(format!(
            "Invalid JSON in 'json_text'. Check line {}, column {}.",
            e.line(),
            e.column()
        ))
    })?;
    match lookup_path(&parsed, path) {
        Some(val) => {
            let rendered = val
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| val.to_string());
            Ok(json!({
                "value": rendered,
                "found": true
            }))
        }
        None => Ok(json!({
            "value": "",
            "found": false
        })),
    }
}

fn handle(call: Invocation) -> Result<Value> {
    let field = |key: &str| {
        call.args[key]
            .as_str()
            .ok_or_else(|| public_error(format!("Provide a string for '{key}'.")))
    };
    match call.action.as_str() {
        "trim_text" => Ok(trim_text(field("text")?)),
        "replace_text" => replace_text(field("text")?, field("from")?, field("to")?),
        "split_text" => Ok(split_text(field("text")?, field("delimiter")?)),
        "extract_field" => extract_field(field("json_text")?, field("path")?),
        _ => Err(public_error(
            "Unknown text action. Check the available actions.",
        )),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    Provider::new(manifest()?, handle).cli().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_requires_a_nonempty_search_string() {
        let actions = manifest().unwrap().actions;
        let replace = actions.iter().find(|a| a.id == "replace_text").unwrap();
        assert!(replace.input["properties"]["from"].get("default").is_none());
        let err = replace_text("abc", "", "x").unwrap_err();
        assert_eq!(
            aci_sdk::public_detail(&err),
            Some(&json!(
                "The 'from' field is empty. Enter the text you want to replace."
            ))
        );
    }

    #[test]
    fn invalid_json_reports_location_without_input() {
        let err = extract_field("{\n\"private\":}", "private").unwrap_err();
        let detail = aci_sdk::public_detail(&err).unwrap().as_str().unwrap();
        assert!(detail.contains("line 2, column"));
        assert!(!detail.contains("private"));
    }

    #[test]
    fn text_operations_and_json_extract() -> Result<()> {
        assert_eq!(trim_text("  你好 \n"), json!({"text": "你好", "length": 2}));
        assert_eq!(
            replace_text("foo bar foo", "foo", "baz")?,
            json!({"text": "baz bar baz", "count": 2})
        );
        assert_eq!(
            split_text("a,b,c", ","),
            json!({"count": 3, "first": "a", "items": ["a", "b", "c"]})
        );
        let sample = r#"{"windows":[{"window_id":"0x00000010","title":"计算器"}]}"#;
        assert_eq!(
            extract_field(sample, "windows.0.window_id")?,
            json!({"value": "0x00000010", "found": true})
        );
        assert_eq!(
            extract_field(sample, "$.windows.0.missing")?,
            json!({"value": "", "found": false})
        );
        Ok(())
    }
}
