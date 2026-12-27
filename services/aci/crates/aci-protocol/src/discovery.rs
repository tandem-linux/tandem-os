//! The first two replies carry no schemas. A detail is a self-contained
//! snapshot for one action, without executable paths or unrelated entities.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSummary {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActionSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: u32,
    pub scope: Scope,
    pub effect: Effect,
}

impl From<&Action> for ActionSummary {
    fn from(a: &Action) -> Self {
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
            description: a.description.clone(),
            version: a.version,
            scope: a.scope,
            effect: a.effect,
        }
    }
}

impl Action {
    pub fn is_callable(&self, record: &Record, grant: &AccessGrant) -> bool {
        record.allowed
            && record.available
            && self.enabled
            && grant.permits(self.effect)
            && (self.scope == Scope::Global || !record.manifest.instances.is_empty())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActionDetail {
    pub app_id: String,
    pub action_id: String,
    pub name: String,
    pub description: String,
    pub version: u32,
    pub scope: Scope,
    pub effect: Effect,
    pub input: Value,
    pub output: Value,
    pub generation: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<Instance>,
}

impl ActionDetail {
    pub fn from_record(record: &Record, a: &Action) -> CallResult<Self> {
        let app = &record.manifest;
        let mut detail = Self {
            app_id: app.id.clone(),
            action_id: a.id.clone(),
            name: a.name.clone(),
            description: a.description.clone(),
            version: a.version,
            scope: a.scope,
            effect: a.effect,
            input: a.input.clone(),
            output: a.output.clone(),
            generation: record.generation.clone(),
            instances: match a.scope {
                Scope::Instance => app.instances.clone(),
                Scope::Global => Vec::new(),
            },
        };
        let mut remaining = MAX_BYTES as isize - encoded_len(&detail);
        expand(app, &mut detail.input, &mut remaining, 0)?;
        expand(app, &mut detail.output, &mut remaining, 0)?;
        Ok(detail)
    }

    /// Reuse the same preflight validator as a caller holding a full catalog.
    pub fn to_manifest(&self) -> Manifest {
        Manifest {
            protocol: 1,
            id: self.app_id.clone(),
            name: self.app_id.clone(),
            description: String::new(),
            entities: vec![],
            instances: self.instances.clone(),
            actions: vec![Action {
                id: self.action_id.clone(),
                name: self.name.clone(),
                description: self.description.clone(),
                version: self.version,
                scope: self.scope,
                effect: self.effect,
                enabled: true,
                input: self.input.clone(),
                output: self.output.clone(),
            }],
        }
    }
}

fn encoded_len(value: &impl Serialize) -> isize {
    serde_json::to_vec(value).expect("JSON contract").len() as isize
}

// Follow only schema positions. A literal "$ref" inside a default is data.
fn expand(app: &Manifest, node: &mut Value, remaining: &mut isize, depth: usize) -> CallResult<()> {
    let invalid = || {
        CallError::new(
            "InvalidSchema",
            "Check the action's local entity references.",
        )
    };
    if depth >= 16 {
        return Err(invalid().into());
    }
    if node.get("$ref").is_some() {
        let resolved = app.resolve(node).map_err(|_| invalid())?;
        *remaining += encoded_len(node) - encoded_len(resolved);
        if *remaining >= 0 {
            *node = resolved.clone();
        }
    }
    if *remaining < 0 {
        return Err(CallError::new(
            "ResponseTooLarge",
            "The expanded action exceeds 1 MiB. Reduce the schema size.",
        )
        .into());
    }
    if let Some(props) = node.get_mut("properties").and_then(Value::as_object_mut) {
        for field in props.values_mut() {
            expand(app, field, remaining, depth + 1)?;
        }
    }
    if let Some(items) = node.get_mut("items") {
        expand(app, items, remaining, depth + 1)?;
    }
    Ok(())
}
