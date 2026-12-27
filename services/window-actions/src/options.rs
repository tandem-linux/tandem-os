//! Argument templates built from the same snapshot and checks as proposals.
//! No template grants access, contains a receipt or substitutes for approval.
use super::{APPS, MODES, Profile, plan};
use serde_json::{Value, json};

pub(super) fn schema(profile: Profile) -> Value {
    let app = json!({"type":"string","enum":APPS});
    let mut schema = json!({
        "type":"object","additionalProperties":false,"required":["phase","layouts","splits"],
        "description":"Intersect with list_actions. Add the enclosing revision to one template. Local approval is mandatory. Never automatically retry a write.",
        "properties":{
           "phase":{"type":"string","enum":["busy","ready","undo_only","unavailable"],
              "description":"Only ready allows a new proposal. undo_only requires your previous receipt."},
           "layouts":{"type":"array","description":"Single-window request_layout arguments.",
              "items":{"type":"object","additionalProperties":false,"required":["app","layout"],
                       "properties":{"app":app,"layout":{"type":"string","enum":MODES}}}},
           "splits":{"type":"array","description":"Two-window request_layout arguments.",
              "items":{"type":"object","additionalProperties":false,"required":["app","layout","pair"],
                       "properties":{"app":app,"layout":{"type":"string","enum":["left"]},"pair":app}}}
        }
    });
    if profile.photos() {
        schema["properties"]["albums"] = json!({
            "type":"array","description":"Templates for request_album on the active selection.",
            "items":{"type":"object","additionalProperties":false,"required":["split_notes"],
                     "properties":{"split_notes":{"type":"boolean"}}}
        });
        schema["required"]
            .as_array_mut()
            .unwrap()
            .push(json!("albums"));
    }
    schema
}

// Check permission before considering a still-present receipt. This same
// decision gates writes even if the caller skips get_options entirely.
enum Access {
    Available,
    Unavailable,
    Busy,
}

fn access(profile: Profile, host: &Value) -> Access {
    if profile == Profile::LocalStatus
        || (profile != Profile::Standard
            && (host["managed"] != true || host["can_propose"] != true))
    {
        Access::Unavailable
    } else if host["busy"] != false {
        Access::Busy
    } else {
        Access::Available
    }
}

pub(super) fn writable(profile: Profile, host: &Value) -> anyhow::Result<()> {
    match access(profile, host) {
        Access::Unavailable => Err(super::reject("Unavailable")),
        Access::Busy => Err(super::reject("Busy")),
        Access::Available => Ok(()),
    }
}

// Only called after context() has validated and de-duplicated up to four IDs.
pub(super) fn project(profile: Profile, host: &Value, state: &Value) -> Value {
    let phase = match access(profile, host) {
        _ if !profile.allows("get_options") => "unavailable",
        Access::Unavailable => "unavailable",
        Access::Busy => "busy",
        Access::Available if state["undo_available"] == true => "undo_only",
        Access::Available => "ready",
    };
    let mut result = json!({"phase":phase,"layouts":[],"splits":[]});
    if profile.photos() {
        result["albums"] = json!([]);
    }
    if phase != "ready" {
        return result;
    }

    let mut offer = |key: &str, action: &str, template: Value| {
        let mut args = template.clone();
        args["revision"] = state["revision"].clone();
        if profile.check_input(action, &args).is_ok() && plan(state, action, &args).is_ok() {
            result[key].as_array_mut().unwrap().push(template);
        }
    };
    let active = &state["active"];
    for mode in MODES {
        offer(
            "layouts",
            "request_layout",
            json!({"app":active,"layout":mode}),
        );
    }
    for row in state["windows"].as_array().unwrap() {
        let other = &row["app"];
        if other == active {
            continue;
        }
        for (left, right) in [(active, other), (other, active)] {
            offer(
                "splits",
                "request_layout",
                json!({"app":left,"layout":"left","pair":right}),
            );
        }
    }
    if profile.photos() {
        for split in [false, true] {
            offer("albums", "request_album", json!({"split_notes":split}));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{context, manifest};
    use anyhow::Result;
    const REV: &str = "0123456789abcdef0123456789abcdef";
    fn host() -> Value {
        json!({"managed":true,"can_propose":true,"busy":false,
            "active":"files","revision":REV,"photo_count":2,"album_visible":false,
            "windows":[{"app":"files","layout":"free"},{"app":"notes","layout":"right"}],
            "receipt":"SECRET","photos":["SECRET"]})
    }

    #[test]
    fn closed_read_only_in_managed_write_profiles() -> Result<()> {
        for p in [
            Profile::Standard,
            Profile::LiveLayout,
            Profile::PhotoCard,
            Profile::LocalStatus,
            Profile::LocalSplit,
            Profile::LocalAlbum { split: false },
            Profile::LocalAlbum { split: true },
        ] {
            let m = manifest(p)?;
            let read = m.actions.iter().find(|a| a.id == "get_options");
            let offered = matches!(p, Profile::LiveLayout | Profile::PhotoCard);
            assert_eq!(read.is_some(), offered);
            assert_eq!(p.check_input("get_options", &json!({})).is_ok(), offered);
            let h = host();
            let mut s = context(p, &h)?;
            assert!(s.get("options").is_none());
            m.check_value(&m.actions[0].output, &s)?;
            if let Some(read) = read {
                m.check_value(&read.input, &json!({}))?;
                for extra in ["revision", "paths", "approve", "allow_layout", "receipt"] {
                    let invalid = json!({(extra):true});
                    assert!(p.check_input("get_options", &invalid).is_err());
                    assert!(m.check_value(&read.input, &invalid).is_err());
                }
                s["options"] = project(p, &h, &s);
                assert_eq!(s["options"].get("albums").is_some(), p.photos());
                m.check_value(&read.output, &s)?;
                assert!(m.check_value(&m.actions[0].output, &s).is_err());
                assert!(!s.to_string().contains("SECRET"));
            }
        }
        Ok(())
    }
    #[test]
    fn options_agree_with_actual_proposals_for_all_active_windows() -> Result<()> {
        for p in [Profile::LiveLayout, Profile::PhotoCard] {
            let m = manifest(p)?;
            for mode in MODES {
                for active in APPS {
                    let mut h = host();
                    h["windows"] = Value::Array(
                        APPS.iter()
                            .map(|id| json!({"app":id,"layout":mode}))
                            .collect(),
                    );
                    h["active"] = json!(active);
                    if *active != "files" {
                        h["photo_count"] = json!(0);
                    }
                    let s = context(p, &h)?;
                    let o = project(p, &h, &s);
                    let mut expected = Vec::new();
                    for app in APPS {
                        for layout in MODES {
                            for pair in std::iter::once(None).chain(APPS.iter().map(Some)) {
                                let mut args = json!({"revision":REV,"app":app,"layout":layout});
                                if let Some(other) = pair {
                                    args["pair"] = json!(other);
                                }
                                if plan(&s, "request_layout", &args).is_ok() {
                                    args.as_object_mut().unwrap().remove("revision");
                                    expected.push(args);
                                }
                            }
                        }
                    }
                    let mut actual = o["layouts"].as_array().unwrap().clone();
                    actual.extend_from_slice(o["splits"].as_array().unwrap());
                    assert_eq!(actual.len(), expected.len());
                    assert!(expected.iter().all(|r| actual.contains(r)));
                    for (name, key) in [
                        ("request_layout", "layouts"),
                        ("request_layout", "splits"),
                        ("request_album", "albums"),
                    ] {
                        if let Some(rows) = o[key].as_array() {
                            let action = m.actions.iter().find(|a| a.id == name).unwrap();
                            for mut args in rows.iter().cloned() {
                                args["revision"] = json!(REV);
                                m.check_value(&action.input, &args)?;
                                p.check_input(name, &args)?;
                                plan(&s, name, &args)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    #[test]
    fn lost_permission_beats_receipt_and_direct_writes() -> Result<()> {
        for p in [Profile::LiveLayout, Profile::PhotoCard] {
            let mut h = host();
            h["undo_available"] = json!(true);
            let state = context(p, &h)?;
            writable(p, &h)?;
            assert_eq!(project(p, &h, &state)["phase"], "undo_only");
            for key in ["managed", "can_propose", "busy"] {
                for value in [json!(key == "busy"), Value::Null, json!("true")] {
                    let mut revoked = h.clone();
                    revoked[key] = value;
                    assert!(writable(p, &revoked).is_err());
                    let expected = if key == "busy" { "busy" } else { "unavailable" };
                    assert_eq!(project(p, &revoked, &state)["phase"], expected);
                }
            }
        }
        assert!(writable(Profile::LocalStatus, &host()).is_err());
        Ok(())
    }

    #[test]
    fn blocked_snapshots_offer_no_writes() -> Result<()> {
        let p = Profile::PhotoCard;
        for (key, value, phase) in [
            ("managed", false, "unavailable"),
            ("can_propose", false, "unavailable"),
            ("busy", true, "busy"),
            ("undo_available", true, "undo_only"),
        ] {
            let mut h = host();
            h[key] = json!(value);
            assert_eq!(
                project(p, &h, &context(p, &h)?),
                json!({"phase":phase,"layouts":[],"splits":[],"albums":[]})
            );
        }
        let mut h = host();
        h["windows"].as_array_mut().unwrap().pop();
        assert_eq!(
            project(p, &h, &context(p, &h)?)["albums"],
            json!([{"split_notes":false}])
        );
        h["album_visible"] = json!(true);
        assert_eq!(project(p, &h, &context(p, &h)?)["albums"], json!([]));
        Ok(())
    }
}
