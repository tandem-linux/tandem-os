//! ACI provider for tandem's own Wayland windows. No display connection, file
//! operations, command execution or remote approval endpoint.
mod options;
mod pipe;
use aci_sdk::{Cancellation, Invocation, Manifest, Provider, public_error};
use anyhow::{Result, ensure};
use pipe::Desktop;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const APPS: &[&str] = &["files", "notes", "settings", "studio"];
const MODES: &[&str] = &["left", "right", "max", "free"];
const GUIDE: &str = "Only listed tandem windows on this Wayland desktop. Include the active window. Reuse this revision once. To split, set app on left and pair on right. Use request_layout, wait for local confirmation, then re-read. Undo with request_undo and your returned receipt or use the local undo button within 60 s. Focus, workspace, manual changes, lock or expiry invalidate it. Never retry an uncertain write automatically.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Profile {
    Standard,
    LiveLayout,
    PhotoCard,
    LocalStatus,
    LocalSplit,
    LocalAlbum { split: bool },
}

impl Profile {
    fn parse(args: &[String]) -> Result<Self> {
        ensure!(
            args.first().map(String::as_str) == Some("--desktop-pipe") && args.len() <= 2,
            "Start from the tandem Wayland desktop"
        );
        Ok(match args.get(1).map(String::as_str) {
            None => Self::Standard,
            Some("--live-layout") => Self::LiveLayout,
            Some("--photo-card") => Self::PhotoCard,
            Some("--local-status") => Self::LocalStatus,
            Some("--local-split") => Self::LocalSplit,
            Some("--local-album") => Self::LocalAlbum { split: false },
            Some("--local-split-album") => Self::LocalAlbum { split: true },
            _ => anyhow::bail!("Unknown desktop profile"),
        })
    }

    fn photos(self) -> bool {
        matches!(self, Self::PhotoCard | Self::LocalAlbum { .. })
    }

    fn local_guide(self) -> Option<&'static str> {
        Some(match self {
            Self::Standard | Self::LiveLayout | Self::PhotoCard => return None,
            Self::LocalStatus => "Read-only window status via get_context. No changes allowed.",
            Self::LocalSplit => {
                "Use request_layout only with app=files, layout=left and pair=notes. Both windows must be visible and one active."
            }
            Self::LocalAlbum { split: false } => {
                "Use request_album only with split_notes=false for 1 to 4 selected photos in active Files. Keep the layout unchanged."
            }
            Self::LocalAlbum { split: true } => {
                "Use request_album only with split_notes=true for 1 to 4 selected photos in active Files. This also tiles Files left and Notes right. Notes must be visible."
            }
        })
    }

    fn allows(self, action: &str) -> bool {
        match action {
            "get_context" => true,
            "get_options" => matches!(self, Self::LiveLayout | Self::PhotoCard),
            "request_layout" => matches!(
                self,
                Self::Standard | Self::LiveLayout | Self::PhotoCard | Self::LocalSplit
            ),
            "request_undo" => matches!(self, Self::Standard | Self::LiveLayout | Self::PhotoCard),
            "request_album" => self.photos(),
            _ => false,
        }
    }

    // The SDK checks the closed schema first. The ACI schema dialect only
    // supports string enums, so enforce the exact boolean here as well.
    fn check_input(self, action: &str, args: &Value) -> Result<()> {
        if !self.allows(action) {
            return Err(reject("InvalidTarget"));
        }
        let exact = match (self, action) {
            (_, "get_context" | "get_options") => json!({}),
            (Self::LocalSplit, _) => json!({
                "revision": args["revision"], "app":"files", "layout":"left", "pair":"notes"
            }),
            (Self::LocalAlbum { split }, _) => json!({
                "revision": args["revision"], "split_notes": split
            }),
            _ => return Ok(()),
        };
        if *args != exact
            || (!matches!(action, "get_context" | "get_options") && !valid_id(&args["revision"]))
        {
            return Err(reject("InvalidTarget"));
        }
        Ok(())
    }
}

const LOCAL_RECOVERY: &str = "Use the current get_context revision once. Wait for local approval and re-read. Never retry an uncertain write automatically. Undo is available only in the desktop UI for up to 60 seconds while the state stays unchanged.";

fn manifest(profile: Profile) -> Result<Manifest> {
    let app = json!({"type":"string","enum":APPS});
    let mode = json!({"type":"string","enum":MODES});
    let revision = json!({"type":"string","description":"Opaque revision from get_context."});
    let result = json!({"type":"object","properties":{
        "status":{"type":"string","enum":["applied","undone"]},
        "revision":{"type":"string"},"receipt":{"type":"string","description":"For undo only. Empty after undo."}
    },"required":["status","revision","receipt"],"additionalProperties":false});
    let mut spec = json!({
        "id":"org.tandem.Windows","name":"tandem 窗口管理",
        "description":"Start here for tandem OS. Get minimal current window context, propose a reversible layout, or request undo. Local approval is mandatory.",
        "actions":[
            {"id":"get_context","name":"查看可用窗口与操作规则","version":1,"scope":"global","effect":"read",
             "description":"First step. Visible app IDs, layout, active app, revision and recovery instructions. No titles, content, paths or screenshots.",
             "input":{"type":"object","properties":{},"required":[],"additionalProperties":false},
             "output":{"type":"object","properties":{
                "revision":{"type":"string"},"active":app,"guide":{"type":"string"},
                "undo_available":{"type":"boolean"},
                "windows":{"type":"array","items":{"type":"object","properties":{"app":app,"layout":mode},
                 "required":["app","layout"],"additionalProperties":false}}
             },"required":["active","revision","windows","undo_available","guide"],"additionalProperties":false}},
            {"id":"request_layout","name":"申请调整窗口布局","version":1,"scope":"global","effect":"write",
             "description":"Propose a preset. For a two-window split use layout=left with a different pair app. Only a local user can apply. Save the returned receipt for undo.",
             "input":{"type":"object","properties":{"revision":revision,"app":app,"layout":mode,"pair":app},
             "required":["revision","app","layout"],"additionalProperties":false},"output":result},
            {"id":"request_undo","name":"申请撤销本次布局","version":1,"scope":"global","effect":"write",
             "description":"Request local approval to restore only the last unchanged layout. Requires its exact receipt and revision. No automatic approval.",
             "input":{"type":"object","properties":{"revision":revision,"receipt":{"type":"string"}},
             "required":["revision","receipt"],"additionalProperties":false},"output":result}
        ]
    });
    // The desktop decides this at provider launch. A caller cannot add
    // the capability by submitting an extra field in a layout proposal.
    if profile.photos() {
        let fields = &mut spec["actions"][0]["output"]["properties"];
        fields["photo_count"] = json!({"type":"integer","minimum":0,"maximum":4});
        fields["album_visible"] = json!({"type":"boolean"});
        spec["actions"][0]["output"]["required"] = json!([
            "active",
            "revision",
            "windows",
            "undo_available",
            "guide",
            "photo_count",
            "album_visible"
        ]);
        spec["actions"][2]["description"] =
            json!("Ask locally to revert the last unchanged layout or temporary photo card.");
        spec["actions"].as_array_mut().unwrap().push(json!({
            "id":"request_album", "name":"申请将选中照片固定为临时相册", "version":1,
            "scope":"global", "effect":"write",
            "description":"Only for an active Files selection of 1 to 4 photos. Use the current revision. Optional split_notes=true also tiles Files left and Notes right in the same approval and undo. A local preview must be approved. No file names, paths or image bytes are shared. Ends when access stops.",
            "input":{"type":"object","properties":{"revision":revision,"split_notes":{"type":"boolean"}},"required":["revision"],"additionalProperties":false},
            "output":result
        }));
    }
    if let Some(guide) = profile.local_guide() {
        spec["description"] = json!(guide);
        let actions = spec["actions"].as_array_mut().unwrap();
        actions.retain(|a| profile.allows(a["id"].as_str().unwrap()));
        actions[0]["description"] = json!(
            "Read visible app IDs, layout, active app, revision, local undo status and session rules. No titles, content, paths or screenshots."
        );
        if let Some(write) = actions.get_mut(1) {
            write["description"] = json!(format!("{guide} {LOCAL_RECOVERY}"));
            write["output"]["properties"]["status"]["enum"] = json!(["applied"]);
            write["output"]["properties"]["receipt"]["description"] =
                json!("Opaque confirmation. Undo is local to the desktop.");
            let input = &mut write["input"];
            if let Profile::LocalAlbum { split } = profile {
                input["required"] = json!(["revision", "split_notes"]);
                input["properties"]["split_notes"]["description"] =
                    json!(format!("Must be {split}."));
            } else {
                input["required"] = json!(["revision", "app", "layout", "pair"]);
                for (key, value) in [("app", "files"), ("layout", "left"), ("pair", "notes")] {
                    input["properties"][key]["enum"] = json!([value]);
                }
            }
        }
    }
    // ACI requires closed outputs with every property present. Keep the
    // existing get_context shape unchanged and offer a separate read.
    if profile.allows("get_options") {
        let mut read = spec["actions"][0].clone();
        read["id"] = json!("get_options");
        read["name"] = json!("查看窗口状态和本次可申请的操作");
        read["description"] = json!(
            "Read the same snapshot as get_context plus applicable options. Choose one template, add the returned revision, request it once and wait for local approval. No writes."
        );
        read["output"]["properties"]["options"] = options::schema(profile);
        read["output"]["required"]
            .as_array_mut()
            .unwrap()
            .push(json!("options"));
        spec["actions"].as_array_mut().unwrap().push(read);
    }
    let m: Manifest = serde_json::from_value(spec)?;
    m.validate()?;
    Ok(m)
}

fn reject(code: &'static str) -> anyhow::Error {
    public_error(json!({"reason":code}))
}

// Whitelist the projection even if the desktop implementation grows new fields.
fn context(profile: Profile, host: &Value) -> Result<Value> {
    let rows = host["windows"]
        .as_array()
        .ok_or_else(|| reject("Unavailable"))?;
    let mut windows = Vec::new();
    let mut ids = Vec::new();
    for row in rows {
        let id = row["app"].as_str().unwrap_or_default();
        let layout = row["layout"].as_str().unwrap_or_default();
        ensure!(APPS.contains(&id) && !ids.contains(&id) && MODES.contains(&layout));
        ids.push(id);
        windows.push(json!({"app":id,"layout":layout}));
    }
    let active = host["active"].as_str().unwrap_or_default();
    ensure!(ids.contains(&active) && valid_id(&host["revision"]));
    let mut result = json!({"revision":host["revision"],"active":active,"windows":windows,
        "undo_available":host["undo_available"]==true,"guide":GUIDE});
    if profile.photos() {
        let count = host["photo_count"]
            .as_u64()
            .ok_or_else(|| reject("Unavailable"))?;
        ensure!(count <= 4 && (active == "files" || count == 0));
        result["photo_count"] = json!(count);
        result["album_visible"] = json!(host["album_visible"] == true);
        result["guide"] = json!(format!(
            "{GUIDE} For a nonempty selected photo set, request_album with the current revision to propose a temporary local album. If asked to also split Files left and Notes right, include split_notes=true. Wait for approval. Never request image paths."
        ));
    }
    if let Some(guide) = profile.local_guide() {
        result["guide"] = if profile == Profile::LocalStatus {
            json!(guide)
        } else {
            json!(format!("{guide} {LOCAL_RECOVERY}"))
        };
    }
    Ok(result)
}

fn valid_id(id: &Value) -> bool {
    id.as_str()
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn plan(state: &Value, action: &str, args: &Value) -> Result<Value> {
    if !valid_id(&args["revision"]) || state["revision"] != args["revision"] {
        return Err(reject("StaleContext"));
    }
    if action == "request_undo" {
        if !valid_id(&args["receipt"]) || state["undo_available"] != true {
            return Err(reject("UndoUnavailable"));
        }
        return Ok(json!({"op":"reverse","revision":args["revision"],"receipt":args["receipt"]}));
    }
    if state["undo_available"] == true {
        return Err(reject("UndoPending"));
    }
    if action == "request_album" {
        if state["active"] != "files"
            || state["photo_count"].as_u64().unwrap_or(0) == 0
            || state["album_visible"] != false
        {
            return Err(reject("SelectionUnavailable"));
        }
        let split = args["split_notes"] == true;
        if split
            && !state["windows"]
                .as_array()
                .is_some_and(|w| w.iter().any(|r| r["app"] == "notes"))
        {
            return Err(reject("InvalidTarget"));
        }
        return Ok(json!({"op":"album","revision":args["revision"],"split_notes":split}));
    }
    ensure!(action == "request_layout");
    let app = args["app"].as_str().unwrap_or_default();
    let mode = args["layout"].as_str().unwrap_or_default();
    let pair = args["pair"].as_str().unwrap_or_default();
    let layout = |id: &str| {
        state["windows"]
            .as_array()?
            .iter()
            .find(|r| r["app"] == id)?["layout"]
            .as_str()
    };
    if !APPS.contains(&app)
        || !MODES.contains(&mode)
        || layout(app).is_none()
        || (!pair.is_empty() && (pair == app || mode != "left" || layout(pair).is_none()))
        || (state["active"] != app && state["active"] != pair)
    {
        return Err(reject("InvalidTarget"));
    }
    if layout(app) == Some(mode) && (pair.is_empty() || layout(pair) == Some("right")) {
        return Err(reject("Unchanged"));
    }
    Ok(json!({"op":"preview","revision":args["revision"],"app":app,"layout":mode,"pair":pair}))
}

fn invoke(
    desktop: &Desktop,
    profile: Profile,
    req: Invocation,
    cancel: Cancellation,
) -> Result<Value> {
    profile.check_input(&req.action, &req.args)?;
    let budget = req.timeout_ms.min(12500).saturating_sub(350);
    if budget < 250 {
        return Err(reject("Deadline"));
    }
    let until = Instant::now() + Duration::from_millis(budget);
    let channel = desktop.open()?;
    channel.send(json!({"op":"state"}))?;
    let host = channel.receive(until, &cancel)?;
    let mut state = context(profile, &host)?;
    if matches!(req.action.as_str(), "get_context" | "get_options") {
        if req.action == "get_options" {
            state["options"] = options::project(profile, &host, &state);
        }
        return Ok(state);
    }
    options::writable(profile, &host)?;
    let mut proposal = plan(&state, &req.action, &req.args)?;
    let left = until.saturating_duration_since(Instant::now()).as_millis();
    if left < 1500 {
        return Err(reject("Deadline"));
    }
    proposal["ms"] = json!((left - 250).min(11000) as u64);
    channel.send(proposal)?;
    let response = (|| -> Result<Value> {
        let confirm = channel.receive(until, &cancel)?;
        ensure!(confirm["status"] == "confirmed" && confirm["revision"] == state["revision"]);
        if cancel.is_cancelled() || Instant::now() >= until {
            return Err(reject("Cancelled"));
        }
        channel.send(json!({"op":"commit","revision":state["revision"]}))?;
        let done = channel.receive(until, &cancel)?;
        let undo = req.action == "request_undo";
        ensure!(valid_id(&done["revision"]) && done["revision"] != state["revision"]);
        ensure!(if undo {
            done["status"] == "undone" && done["receipt"] == ""
        } else {
            done["status"] == "applied" && valid_id(&done["receipt"])
        });
        Ok(json!({"status":done["status"],"revision":done["revision"],"receipt":done["receipt"]}))
    })();
    if response.is_err() {
        let _ = channel.send(json!({"op":"cancel"}));
    }
    response
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let profile = Profile::parse(&std::env::args().skip(1).collect::<Vec<_>>())?;
    let desktop = Desktop::start();
    Provider::with_cancellation(manifest(profile)?, move |req, cancel| {
        invoke(&desktop, profile, req, cancel)
    })
    .serve_uds()
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    const REV: &str = "0123456789abcdef0123456789abcdef";
    fn sample() -> Value {
        json!({"revision":REV,"active":"notes","windows":[
            {"app":"files","layout":"free","path":"not public"},
            {"app":"notes","layout":"max","title":"not public"}],"other":"not public"})
    }
    #[test]
    fn projection_is_closed() -> Result<()> {
        let m = manifest(Profile::Standard)?;
        let state = context(Profile::Standard, &sample())?;
        m.check_value(&m.actions[0].output, &state)?;
        assert!(!state.to_string().contains("not public"));
        for key in ["approve", "force", "code", "title", "command", "x"] {
            let mut a = json!({"revision":REV,"app":"notes","layout":"left"});
            a[key] = json!(true);
            assert!(m.check_value(&m.actions[1].input, &a).is_err());
        }
        Ok(())
    }
    #[test]
    fn target_and_revision_are_exact() -> Result<()> {
        let state = context(Profile::Standard, &sample())?;
        let mut args = json!({"revision":REV,"app":"files","layout":"left","pair":"notes"});
        assert_eq!(plan(&state, "request_layout", &args)?["pair"], "notes");
        for (k, v) in [
            ("pair", "files"),
            ("pair", "studio"),
            ("layout", "max"),
            ("app", "unknown"),
            ("revision", "old"),
        ] {
            let mut bad = args.clone();
            bad[k] = json!(v);
            assert!(plan(&state, "request_layout", &bad).is_err());
        }
        args.as_object_mut().unwrap().remove("pair");
        assert!(plan(&state, "request_layout", &args).is_err());
        args["app"] = json!("notes");
        assert!(plan(&state, "request_layout", &args).is_ok());
        args["layout"] = json!("max");
        assert!(plan(&state, "request_layout", &args).is_err());
        Ok(())
    }
    #[test]
    fn only_scoped_album_proposals() -> Result<()> {
        assert_eq!(manifest(Profile::Standard)?.actions.len(), 3);
        let m = manifest(Profile::PhotoCard)?;
        let mut source = sample();
        source["active"] = json!("files");
        let args = json!({"revision":REV});
        source["photo_count"] = json!(0);
        assert!(
            plan(
                &context(Profile::PhotoCard, &source)?,
                "request_album",
                &args
            )
            .is_err()
        );
        source["photo_count"] = json!(2);
        source["photos"] = json!(["not public"]);
        let state = context(Profile::PhotoCard, &source)?;
        m.check_value(&m.actions[0].output, &state)?;
        assert!(!state.to_string().contains("not public"));
        assert_eq!(plan(&state, "request_album", &args)?["op"], "album");
        for field in ["paths", "approve", "ref", "url", "scope"] {
            let mut bad = args.clone();
            bad[field] = json!("arbitrary");
            assert!(m.check_value(&m.actions[3].input, &bad).is_err());
        }
        let combo = json!({"revision":REV,"split_notes":true});
        m.check_value(&m.actions[3].input, &combo)?;
        assert_eq!(plan(&state, "request_album", &combo)?["split_notes"], true);
        let mut no_notes = state.clone();
        no_notes["windows"].as_array_mut().unwrap().pop();
        assert!(plan(&no_notes, "request_album", &combo).is_err());
        source["active"] = json!("notes");
        assert!(context(Profile::PhotoCard, &source).is_err());
        Ok(())
    }
    #[test]
    fn one_live_undo_slot() -> Result<()> {
        let mut state = context(Profile::Standard, &sample())?;
        let args = json!({"revision":REV,"receipt":REV});
        assert!(plan(&state, "request_undo", &args).is_err());
        state["undo_available"] = json!(true);
        assert!(plan(&state, "request_undo", &args).is_ok());
        assert!(
            plan(
                &state,
                "request_layout",
                &json!({"revision":REV,"app":"notes","layout":"left"})
            )
            .is_err()
        );
        Ok(())
    }
    #[test]
    fn desktop_flags_are_exclusive_and_closed() -> Result<()> {
        let parse =
            |args: &[&str]| Profile::parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(parse(&["--desktop-pipe"])?, Profile::Standard);
        assert_eq!(
            parse(&["--desktop-pipe", "--photo-card"])?,
            Profile::PhotoCard
        );
        for args in [
            &[][..],
            &["--local-status"],
            &["--desktop-pipe", "--local-unknown"],
            &["--desktop-pipe", "--local-status", "--photo-card"],
            &["--desktop-pipe", "--photo-card", "--local-split"],
        ] {
            assert!(parse(args).is_err());
        }
        Ok(())
    }

    #[test]
    fn local_catalog_and_context_only_offer_the_current_task() -> Result<()> {
        let mut host = sample();
        host["active"] = json!("files");
        host["photo_count"] = json!(2);
        for (flag, write, photos) in [
            ("--local-status", None, false),
            ("--local-split", Some("request_layout"), false),
            ("--local-album", Some("request_album"), true),
            ("--local-split-album", Some("request_album"), true),
        ] {
            let profile = Profile::parse(&["--desktop-pipe".into(), flag.into()])?;
            let m = manifest(profile)?;
            let state = context(profile, &host)?;
            m.check_value(&m.actions[0].output, &state)?;
            assert_eq!(state.get("photo_count").is_some(), photos);
            assert_eq!(state.get("album_visible").is_some(), photos);
            let actions = m.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>();
            assert_eq!(
                actions,
                std::iter::once("get_context")
                    .chain(write)
                    .collect::<Vec<_>>()
            );
            let published = format!("{} {}", serde_json::to_string(&m)?, state["guide"]);
            for action in ["request_layout", "request_album", "request_undo"] {
                assert_eq!(published.contains(action), Some(action) == write);
            }
            profile.check_input("get_context", &json!({}))?;
            assert!(
                profile
                    .check_input("get_context", &json!({"photo_count":true}))
                    .is_err()
            );
            assert!(
                profile
                    .check_input("request_undo", &json!({"revision":REV,"receipt":REV}))
                    .is_err()
            );
            assert!(profile.check_input("request_other", &json!({})).is_err());
        }
        Ok(())
    }

    #[test]
    fn local_split_is_files_left_notes_right_only() -> Result<()> {
        let p = Profile::LocalSplit;
        let m = manifest(p)?;
        let schema = &m.actions[1].input;
        let args = json!({"revision":REV,"app":"files","layout":"left","pair":"notes"});
        m.check_value(schema, &args)?;
        p.check_input("request_layout", &args)?;
        assert!(
            Profile::LocalStatus
                .check_input("request_layout", &args)
                .is_err()
        );
        assert!(
            Profile::LocalAlbum { split: true }
                .check_input("request_layout", &args)
                .is_err()
        );
        for (key, value) in [
            ("app", "notes"),
            ("layout", "right"),
            ("pair", "settings"),
            ("force", "true"),
        ] {
            let mut bad = args.clone();
            bad[key] = json!(value);
            assert!(m.check_value(schema, &bad).is_err());
            assert!(p.check_input("request_layout", &bad).is_err());
        }
        let single = json!({"revision":REV,"app":"files","layout":"left"});
        assert!(m.check_value(schema, &single).is_err());
        assert!(p.check_input("request_layout", &single).is_err());
        Ok(())
    }

    #[test]
    fn local_album_requires_the_exact_explicit_boolean() -> Result<()> {
        for split in [false, true] {
            let p = Profile::LocalAlbum { split };
            let m = manifest(p)?;
            let schema = &m.actions[1].input;
            let args = json!({"revision":REV,"split_notes":split});
            m.check_value(schema, &args)?;
            p.check_input("request_album", &args)?;
            assert!(
                Profile::LocalStatus
                    .check_input("request_album", &args)
                    .is_err()
            );
            assert!(
                Profile::LocalSplit
                    .check_input("request_album", &args)
                    .is_err()
            );
            assert!(m.check_value(schema, &json!({"revision":REV})).is_err());
            for bad in [
                json!({"revision":REV}),
                json!({"revision":REV,"split_notes":!split}),
                json!({"revision":REV,"split_notes":split.to_string()}),
                json!({"revision":REV,"split_notes":split,"approve":true}),
                json!({"revision":"old","split_notes":split}),
            ] {
                assert!(p.check_input("request_album", &bad).is_err());
            }
        }
        Ok(())
    }
}
