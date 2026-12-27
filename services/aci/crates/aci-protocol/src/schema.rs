//! Closed, typed JSON Schema subset. Entity references are local to the manifest.
use super::*;
use anyhow::bail;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Fields {
    AllowOptional,
    AllRequired,
}

// Keep low-level rule identifiers in the error chain for SDK diagnostics.
// Public messages contain the field path and an English correction.
#[derive(Debug)]
struct Mismatch(&'static str, String);

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.0, self.1)
    }
}
impl std::error::Error for Mismatch {}

pub(super) fn invalid_arguments(error: anyhow::Error) -> anyhow::Error {
    let message = error
        .chain()
        .map(|cause| match cause.downcast_ref::<Mismatch>() {
            Some(issue) => issue.1.clone(),
            None => cause.to_string(),
        })
        .collect::<Vec<_>>()
        .join(": ");
    error.context(CallError::new("InvalidArguments", message))
}

impl Manifest {
    pub fn resolve<'a>(&'a self, mut schema: &'a Value) -> Result<&'a Value> {
        for _ in 0..=16 {
            let Some(id) = schema.get("$ref") else {
                return Ok(schema);
            };
            ensure!(
                schema.as_object().is_some_and(|o| o.len() == 1),
                "InvalidRef"
            );
            schema = &self
                .entities
                .iter()
                .find(|e| id == &e.id)
                .context("UnknownEntity")?
                .schema;
        }
        bail!("CyclicEntity")
    }
    pub(super) fn check_schema(
        &self,
        schema: &Value,
        fields_policy: Fields,
        depth: usize,
        budget: &mut usize,
    ) -> Result<()> {
        ensure!(depth < 16, "SchemaDepth");
        *budget = budget.checked_sub(1).context("SchemaTooLarge")?;
        let s = self.resolve(schema)?;
        let fields = s.as_object().context("SchemaMustBeObject")?;
        let kind = s["type"].as_str().context("MissingType")?;
        for key in fields.keys() {
            ensure!(
                matches!(
                    key.as_str(),
                    "type" | "title" | "description" | "default" | "enum"
                ) || match kind {
                    "object" => matches!(
                        key.as_str(),
                        "properties" | "required" | "additionalProperties"
                    ),
                    "array" => key == "items",
                    "number" | "integer" => matches!(key.as_str(), "minimum" | "maximum"),
                    _ => false,
                },
                "UnsupportedKeyword: {key}"
            );
        }
        match kind {
            "object" => {
                let props = s["properties"].as_object().context("MissingProperties")?;
                let req = s["required"].as_array().context("MissingRequired")?;
                ensure!(
                    props.len() <= 256 && s["additionalProperties"] == false,
                    "ObjectMustBeClosed"
                );
                let mut seen = BTreeSet::new();
                for field in req {
                    let key = field.as_str().context("InvalidRequired")?;
                    ensure!(
                        props.contains_key(key) && seen.insert(key),
                        "InvalidRequired"
                    );
                }
                ensure!(
                    fields_policy == Fields::AllowOptional || req.len() == props.len(),
                    "OutputFieldsMustBeRequired"
                );
                for child in props.values() {
                    self.check_schema(child, fields_policy, depth + 1, budget)?;
                }
            }
            "array" => self.check_schema(&s["items"], fields_policy, depth + 1, budget)?,
            "number" | "integer" => {
                if let (Some(min), Some(max)) = (s["minimum"].as_f64(), s["maximum"].as_f64()) {
                    ensure!(min <= max, "InvalidRange");
                }
                for k in ["minimum", "maximum"] {
                    ensure!(s.get(k).is_none_or(Value::is_number), "InvalidRange")
                }
            }
            "string" | "boolean" | "null" => (),
            _ => bail!("UnsupportedType: {kind}"),
        }
        if let Some(values) = s.get("enum") {
            ensure!(
                kind == "string"
                    && values
                        .as_array()
                        .is_some_and(|vs| !vs.is_empty() && vs.iter().all(Value::is_string)),
                "ExpectedStringEnum"
            );
        }
        if let Some(default) = s.get("default") {
            self.check_value(s, default)?
        }
        Ok(())
    }
    pub fn check_value(&self, schema: &Value, v: &Value) -> Result<()> {
        let s = self.resolve(schema)?;
        match s["type"].as_str() {
            Some("object") => {
                let props = s["properties"].as_object().context("MissingProperties")?;
                let obj = v
                    .as_object()
                    .ok_or_else(|| Mismatch("WrongFields", "Provide a JSON object.".into()))?;
                for field in s["required"].as_array().context("MissingRequired")? {
                    let key = field.as_str().context("InvalidRequired")?;
                    if !obj.contains_key(key) {
                        bail!(Mismatch(
                            "WrongFields",
                            format!("The required field '{key}' is missing.")
                        ));
                    }
                }
                if let Some(key) = obj.keys().find(|k| !props.contains_key(*k)) {
                    let name = &key[..key.floor_char_boundary(80)];
                    bail!(Mismatch(
                        "WrongFields",
                        format!("Remove the unexpected field {name:?}.")
                    ));
                }
                for (k, value) in obj {
                    self.check_value(&props[k], value)
                        .with_context(|| format!("Field '{k}'"))?;
                }
            }
            Some("array") => {
                let items = v
                    .as_array()
                    .ok_or_else(|| Mismatch("ExpectedArray", "Provide an array.".into()))?;
                for (i, e) in items.iter().enumerate() {
                    self.check_value(&s["items"], e)
                        .with_context(|| format!("item {i}"))?
                }
            }
            Some("number" | "integer") => {
                let n = v
                    .as_f64()
                    .ok_or_else(|| Mismatch("ExpectedNumber", "Provide a number.".into()))?;
                ensure!(
                    s["type"] != "integer" || v.is_i64() || v.is_u64(),
                    Mismatch("ExpectedInteger", "Provide a whole number.".into())
                );
                if let Some(min) = s["minimum"].as_f64()
                    && n < min
                {
                    bail!(Mismatch(
                        "OutOfRange",
                        format!("Use a value of at least {min}.")
                    ));
                }
                if let Some(max) = s["maximum"].as_f64()
                    && n > max
                {
                    bail!(Mismatch(
                        "OutOfRange",
                        format!("Use a value of at most {max}.")
                    ));
                }
            }
            Some("string") => ensure!(
                v.is_string(),
                Mismatch("ExpectedString", "Provide a string.".into())
            ),
            Some("boolean") => ensure!(
                v.is_boolean(),
                Mismatch("ExpectedBoolean", "Use true or false.".into())
            ),
            Some("null") => ensure!(v.is_null(), Mismatch("ExpectedNull", "Use null.".into())),
            _ => bail!("UnknownType"),
        }
        ensure!(
            s["enum"].as_array().is_none_or(|a| a.contains(v)),
            Mismatch(
                "InvalidOption",
                "Choose one of the values listed in the field's enum.".into()
            )
        );
        Ok(())
    }

    /// Prepare one execution against the manager's validated manifest. Validate
    /// the caller's ID and required fields before replacing the ID or filling
    /// defaults. No changes to the caller's original snapshot are required.
    pub fn prepare_dispatch(
        &self,
        mut req: Invocation,
        dispatch_id: String,
    ) -> Result<(&Action, Invocation)> {
        let action = self.validate_request(&req)?;
        ensure!((1..=128).contains(&dispatch_id.len()), "InvalidDispatchId");
        req.request_id = dispatch_id;
        let mut remaining = MAX_BYTES
            .checked_sub(serde_json::to_vec(&req)?.len())
            .ok_or_else(too_large)?;
        self.fill_defaults(&action.input, &mut req.args, &mut remaining, 0)?;
        Ok((action, req))
    }

    fn fill_defaults(
        &self,
        schema: &Value,
        value: &mut Value,
        remaining: &mut usize,
        depth: usize,
    ) -> Result<()> {
        ensure!(depth < 16, "SchemaDepth");
        let s = self.resolve(schema)?;
        match value {
            Value::Object(obj) => {
                for (key, child) in s["properties"].as_object().context("MissingProperties")? {
                    let child = self.resolve(child)?;
                    if !obj.contains_key(key)
                        && let Some(default) = child.get("default")
                    {
                        // Arrays can repeat a large default many times. Account
                        // for the encoded key, colon and comma before cloning it.
                        let growth = serde_json::to_vec(key)?.len()
                            + 1
                            + serde_json::to_vec(default)?.len()
                            + usize::from(!obj.is_empty());
                        *remaining = remaining.checked_sub(growth).ok_or_else(too_large)?;
                        obj.insert(key.clone(), default.clone());
                    }
                    if let Some(item) = obj.get_mut(key) {
                        self.fill_defaults(child, item, remaining, depth + 1)?;
                    }
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.fill_defaults(&s["items"], item, remaining, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn too_large() -> CallError {
    CallError::new(
        "RequestTooLarge",
        "The execution request exceeds 1 MiB. Reduce the input size or split the request.",
    )
}
