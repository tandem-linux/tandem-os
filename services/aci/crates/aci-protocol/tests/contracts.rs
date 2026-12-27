//! Public ACI wire contracts, independent of a manager or graphical session.
use aci_protocol::{Invocation, Manifest, Scope};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs::File, path::Path};

fn manifest() -> Manifest {
    serde_json::from_value(json!({
        "id": "org.example.Documents",
        "name": "Documents",
        "instances": [{"id":"A","label":"Document A","revision":7}],
        "entities": [{
            "id": "Page",
            "schema": {"type":"integer","minimum":1,"maximum":100}
        }],
        "actions": [{
            "id": "render",
            "name": "Render pages",
            "version": 2,
            "scope": "instance",
            "input": {
                "type": "object",
                "properties": {
                    "pages": {"type":"array","items":{"$ref":"Page"}},
                    "format": {"type":"string","enum":["pdf","svg"]}
                },
                "required": ["pages","format"],
                "additionalProperties": false
            },
            "output": {"$ref":"Page"}
        }]
    }))
    .unwrap()
}

fn request() -> Invocation {
    Invocation {
        request_id: "test-1".into(),
        app: "org.example.Documents".into(),
        action: "render".into(),
        version: 2,
        args: json!({"pages":[1,100],"format":"pdf"}),
        instance: Some("A".into()),
        revision: Some(7),
        generation: "registration-1".into(),
        timeout_ms: 1000,
    }
}

fn rejected<T: std::fmt::Debug>(result: Result<T>, reason: &str) {
    let error = result.expect_err("invalid contract was accepted");
    assert!(
        error.chain().any(|e| e.to_string().starts_with(reason)),
        "expected {reason}, got {error:#}"
    );
}

#[test]
fn identifiers_are_bounded_and_unique_in_each_namespace() -> Result<()> {
    manifest().validate()?;
    let mut m = manifest();
    for id in ["", "has space", "app/name", "x@1", &"a".repeat(129)] {
        m.id = id.into();
        rejected(m.validate(), "InvalidIdentifier");
    }
    let mut m = manifest();
    m.actions.push(m.actions[0].clone());
    rejected(m.validate(), "InvalidIdentifier");
    let mut m = manifest();
    m.instances.push(m.instances[0].clone());
    rejected(m.validate(), "InvalidIdentifier");
    let mut m = manifest();
    m.entities.push(m.entities[0].clone());
    rejected(m.validate(), "InvalidIdentifier");
    Ok(())
}

#[test]
fn schemas_are_closed_and_require_object_inputs() {
    let mut m = manifest();
    m.actions[0].input["additionalProperties"] = json!(true);
    rejected(m.validate(), "ObjectMustBeClosed");
    for invalid in [json!(["other"]), json!(["pages", "pages"]), json!([true])] {
        let mut m = manifest();
        m.actions[0].input["required"] = invalid;
        rejected(m.validate(), "InvalidRequired");
    }
    let mut m = manifest();
    m.actions[0].input = json!({"type": "string"});
    rejected(m.validate(), "InvalidInputSchema");
    for (schema, reason) in [
        (
            json!({"type":"integer","minimum":2,"maximum":1}),
            "InvalidRange",
        ),
        (json!({"type":"number","minimum":"0"}), "InvalidRange"),
        (json!({"type":"string","enum":[]}), "ExpectedStringEnum"),
        (
            json!({"type":"string","enum":["ok",false]}),
            "ExpectedStringEnum",
        ),
        (
            json!({"type":"string","enum":["ok"],"default":"bad"}),
            "InvalidOption",
        ),
    ] {
        let mut m = manifest();
        m.entities[0].schema = schema;
        rejected(m.validate(), reason);
    }
}

#[test]
fn dispatch_fills_only_omitted_optional_inputs() -> Result<()> {
    let mut m = manifest();
    m.actions[0].input = json!({
        "type":"object", "required":["query"], "additionalProperties":false,
        "properties":{
            "query":{"type":"string","default":"placeholder"},
            "cursor":{"type":"string"},
            "limit":{"type":"integer","minimum":0,"maximum":50,"default":10},
            "preview":{"type":"boolean","default":true},
            "label":{"type":"string","default":"all"},
            "nothing":{"type":"null","default":null}
        }
    });
    m.validate()?;
    let prepare =
        |args: Value| m.prepare_dispatch(Invocation { args, ..request() }, "dispatch".into());
    let (_, req) = prepare(json!({"query":"issue"}))?;
    assert_eq!(req.request_id, "dispatch");
    assert_eq!(
        req.args,
        json!({"query":"issue","limit":10,"preview":true,"label":"all","nothing":null})
    );
    let explicit = json!({"query":"issue","limit":0,"preview":false,"label":"","nothing":null});
    assert_eq!(prepare(explicit.clone())?.1.args, explicit);
    for bad in [
        json!({}),
        json!({"query":"x","extra":false}),
        json!({"query":"x","limit":null}),
        json!({"query":"x","limit":51}),
        json!({"query":"x","limit":"10"}),
    ] {
        let err = prepare(bad)
            .unwrap_err()
            .downcast::<aci_protocol::CallError>()?;
        assert_eq!(err.code, "InvalidArguments");
    }
    let mut invalid = request();
    invalid.request_id.clear();
    rejected(
        m.prepare_dispatch(invalid, "dispatch".into()),
        "InvalidRequest",
    );
    Ok(())
}

#[test]
fn nested_defaults_follow_local_entities_and_do_not_create_missing_parents() -> Result<()> {
    let mut m = manifest();
    m.entities[0].schema["default"] = json!(1);
    let item = json!({
        "type":"object","properties":{"page":{"$ref":"Page"}},
        "required":[],"additionalProperties":false
    });
    m.entities.push(aci_protocol::Entity {
        id: "Item".into(),
        schema: item.clone(),
    });
    m.actions[0].input = json!({
        "type":"object","required":[],"additionalProperties":false,
        "properties":{
            "omitted":{"$ref":"Item"},
            "options":item,
            "items":{"type":"array","items":{"$ref":"Item"},"default":[{},{"page":3}]}
        }
    });
    m.actions[0].input["properties"]["options"]["default"] = json!({});
    m.validate()?;
    let prepare =
        |args: Value| m.prepare_dispatch(Invocation { args, ..request() }, "dispatch".into());
    let (_, req) = prepare(json!({}))?;
    assert_eq!(
        req.args,
        json!({"options":{"page":1},"items":[{"page":1},{"page":3}]})
    );
    assert_eq!(prepare(json!({"items":[]}))?.1.args["items"], json!([]));
    assert_eq!(
        prepare(json!({"items":[{}]}))?.1.args["items"],
        json!([{"page":1}])
    );
    rejected(prepare(json!({"items":[{"page":0}]})), "OutOfRange");
    // Neither shared entities nor array items relax the output contract.
    m.actions[0].output = json!({"type":"array","items":{"$ref":"Item"}});
    rejected(m.validate(), "OutputFieldsMustBeRequired");
    Ok(())
}

#[test]
fn defaults_must_be_valid_and_fit_the_dispatch_budget() -> Result<()> {
    let mut m = manifest();
    m.actions[0].input = json!({
        "type":"object","required":["rows"],"additionalProperties":false,
        "properties":{"rows":{"type":"array","items":{
            "type":"object","required":[],"additionalProperties":false,
            "properties":{"body":{"type":"string","default":123}}
        }}}
    });
    rejected(m.validate(), "ExpectedString");
    m.actions[0].input["properties"]["rows"]["items"]["properties"]["body"]["default"] =
        json!("a".repeat(aci_protocol::MAX_BYTES / 2));
    m.validate()?;
    let req = Invocation {
        args: json!({"rows":[{},{}]}),
        ..request()
    };
    let err = m
        .prepare_dispatch(req, "dispatch".into())
        .unwrap_err()
        .downcast::<aci_protocol::CallError>()?;
    assert_eq!(err.code, "RequestTooLarge");
    Ok(())
}

#[test]
fn invocation_checks_all_fields_array_items_bounds_and_enums() -> Result<()> {
    let m = manifest();
    let mut req = request();
    m.validate_request(&req)?;
    for (args, reason) in [
        (json!({"pages":[1]}), "WrongFields"),
        (json!({"pages":[],"format":"svg","extra":1}), "WrongFields"),
        (json!({"pages":1,"format":"pdf"}), "ExpectedArray"),
        (json!({"pages":[1,2.5],"format":"pdf"}), "ExpectedInteger"),
        (json!({"pages":[1,0],"format":"pdf"}), "OutOfRange"),
        (json!({"pages":[101],"format":"pdf"}), "OutOfRange"),
        (json!({"pages":[2],"format":"png"}), "InvalidOption"),
    ] {
        req.args = args;
        rejected(m.validate_request(&req), reason);
    }
    m.check_value(&m.actions[0].output, &json!(100))?;
    rejected(
        m.check_value(&m.actions[0].output, &json!(101)),
        "OutOfRange",
    );
    Ok(())
}

#[test]
fn entity_references_must_resolve_locally_and_terminate() {
    let mut m = manifest();
    m.actions[0].output = json!({"$ref":"Missing"});
    rejected(m.validate(), "UnknownEntity");
    m.actions[0].output = json!({"$ref":"Page","type":"integer"});
    rejected(m.validate(), "InvalidRef");
    let mut m = manifest();
    m.entities[0].schema = json!({"$ref":"Other"});
    m.entities.push(aci_protocol::Entity {
        id: "Other".into(),
        schema: json!({"$ref":"Page"}),
    });
    rejected(m.validate(), "CyclicEntity");
    let mut m = manifest();
    m.entities[0].schema = json!({"type":"array","items":{"$ref":"Page"}});
    assert!(m.validate().is_err(), "structural cycle was accepted");
}

#[test]
fn an_instance_call_cannot_follow_a_changed_or_closed_window() -> Result<()> {
    let mut m = manifest();
    let mut req = request();
    m.validate_request(&req)?;
    m.instances[0].revision += 1;
    rejected(m.validate_request(&req), "StaleContext");
    req.revision = None;
    rejected(m.validate_request(&req), "StaleContext");
    m.instances.clear();
    rejected(m.validate_request(&req), "InstanceGone");
    m.actions[0].scope = Scope::Global;
    rejected(m.validate_request(&req), "UnexpectedInstance");
    req.instance = None;
    m.validate_request(&req)?;
    Ok(())
}

#[test]
fn invocation_respects_version_availability_and_timeout_boundaries() -> Result<()> {
    let mut m = manifest();
    for timeout_ms in [1, 20_000] {
        m.validate_request(&Invocation {
            timeout_ms,
            ..request()
        })?;
    }
    for timeout_ms in [0, 20_001] {
        rejected(
            m.validate_request(&Invocation {
                timeout_ms,
                ..request()
            }),
            "InvalidRequest",
        );
    }
    rejected(
        m.validate_request(&Invocation {
            version: 1,
            ..request()
        }),
        "VersionMismatch",
    );
    m.actions[0].enabled = false;
    rejected(m.validate_request(&request()), "Disabled");
    Ok(())
}

#[test]
fn revision_binds_binary_path_and_contract_but_not_live_state() -> Result<()> {
    // Reuse two distinct read-only fixtures. Vary only the path or only the
    // opened file to isolate each component of the registration fingerprint.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    let path = dir.join("tests/contracts.rs");
    let other = dir.join("Cargo.toml");
    let mut m = manifest();
    let original = m.fingerprint(&path)?;
    assert_eq!(original, m.fingerprint_file(&path, File::open(&path)?)?);
    assert_ne!(original, m.fingerprint_file(&other, File::open(&path)?)?);
    assert_ne!(original, m.fingerprint_file(&path, File::open(&other)?)?);
    m.instances.clear();
    assert_eq!(original, m.fingerprint(&path)?);
    m.actions[0].enabled = false;
    assert_eq!(original, m.fingerprint(&path)?);
    m.entities[0].schema["maximum"] = Value::from(101);
    assert_ne!(original, m.fingerprint(&path)?);
    Ok(())
}

#[test]
fn legacy_record_reads_old_flag_but_writes_allowed() -> Result<()> {
    let old = json!({"manifest":manifest(),"revision":"rev","source":"/bin/app",
        "available":true,"approved":true,"on_demand":true,"generation":"old"});
    let record: aci_protocol::Record = serde_json::from_value(old)?;
    assert!(record.allowed);
    let new = serde_json::to_value(record)?;
    assert_eq!(new["allowed"], true);
    assert!(new.get("approved").is_none());
    Ok(())
}

#[test]
fn binary_hash_is_independent_of_descriptor_offset() -> Result<()> {
    let mut file = File::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))?;
    let digest = aci_protocol::file_sha256(&mut file)?;
    assert_eq!(digest.len(), 64);
    assert_eq!(digest, aci_protocol::file_sha256(&mut file)?);
    Ok(())
}

#[test]
fn call_errors_preserve_arbitrary_public_json_and_do_not_trust_provider_status() {
    use aci_protocol::{CallError, ProviderFailure, WriteOutcome};
    let schema: Value = serde_json::from_str(include_str!("../call-error.schema.json")).unwrap();
    for example in schema["examples"].as_array().unwrap() {
        let err: CallError = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(json!(err), *example);
    }
    for detail in [
        json!(null),
        json!(false),
        json!([1, "plain"]),
        json!(42),
        json!({"code":"AccessDenied","outcome":"not_started"}),
    ] {
        let wire = ProviderFailure::Public(detail.clone()).to_wire();
        let err = ProviderFailure::from_wire(&wire)
            .unwrap()
            .into_call_error()
            .for_write(true);
        assert_eq!(err.code, "ProviderFailed");
        assert_eq!(err.outcome, Some(WriteOutcome::Unknown));
        assert_eq!(err.suberr, Some(detail));
        assert_eq!(CallError::from_wire(&err.to_wire()), Some(err));
    }
    assert!(CallError::from_wire("ActionFailed").is_none());
    assert!(
        ProviderFailure::from_wire("ACI_PROVIDER_ERROR_V1:{")
            .unwrap()
            .into_call_error()
            .suberr
            .is_none()
    );
}

#[test]
fn large_provider_details_degrade_to_bounded_utf8_text() {
    use aci_protocol::ProviderFailure;
    for value in [
        json!("ö文".repeat(3000)),
        json!({"cause":"a".repeat(10000)}),
        json!("\u{0001}".repeat(5000)),
    ] {
        let wire = ProviderFailure::Public(value).to_wire();
        assert!(wire.len() <= 4096 + "ACI_PROVIDER_ERROR_V1:".len());
        let detail = ProviderFailure::from_wire(&wire)
            .unwrap()
            .into_call_error()
            .suberr
            .unwrap();
        let text = detail.as_str().unwrap();
        assert!(text.ends_with("[truncated]"));
        assert!(!text.contains('�'));
    }
}

#[test]
fn argument_errors_include_nested_paths_and_bounds_but_no_raw_input() {
    use aci_protocol::CallError;
    let m = manifest();
    let mut req = request();
    req.args["pages"] = json!([1, 123456789]);
    let err = m
        .validate_request(&req)
        .unwrap_err()
        .downcast::<CallError>()
        .unwrap();
    assert_eq!(err.code, "InvalidArguments");
    assert_eq!(
        err.message,
        "Field 'pages': item 1: Use a value of at most 100."
    );
    assert_eq!(err.suberr, None);
}

#[test]
fn single_action_contract_inlines_only_schema_references_and_limits_growth() -> Result<()> {
    use aci_protocol::{ActionDetail, MAX_BYTES, Record};
    let mut record: Record = serde_json::from_value(json!({
        "manifest": manifest(), "generation": "registration-1",
        "revision":"fingerprint", "source":"/unused", "available":true,
        "allowed":true, "on_demand":false
    }))?;
    let detail = ActionDetail::from_record(&record, &record.manifest.actions[0]).unwrap();
    assert_eq!(detail.input["properties"]["pages"]["items"], detail.output);
    assert_eq!(detail.output["maximum"], 100);
    assert_eq!(detail.instances[0].revision, 7);
    let single = detail.to_manifest();
    single.validate()?;
    single.validate_request(&request())?;

    record.manifest.actions[0].scope = Scope::Global;
    let detail = ActionDetail::from_record(&record, &record.manifest.actions[0]).unwrap();
    assert!(detail.instances.is_empty());
    record.manifest.entities[0].schema["description"] = json!("x".repeat(MAX_BYTES / 2));
    record.manifest.validate()?;
    assert!(serde_json::to_vec(&record.manifest)?.len() < MAX_BYTES);
    let err = ActionDetail::from_record(&record, &record.manifest.actions[0]).unwrap_err();
    assert_eq!(err.code, "ResponseTooLarge");
    Ok(())
}
