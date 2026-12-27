use super::*;
use serde_json::{Value, json};

const OWN: Binding = Binding {
    child_pid: 101,
    window: 5,
    workspace: 6,
    grant_revision: 8,
};

fn row() -> Value {
    json!({"id":5,"pid":101,"app_id":"org.tandem.LabOwn","workspace_id":6,"title":"private","is_focused":true,"is_floating":false})
}

fn workspace() -> Value {
    json!({"id":6,"output":"DP-1","is_active":true,"is_focused":true,"active_window_id":5})
}

fn empty_workspace(id: u64, output: &str, active: bool) -> Value {
    json!({"id":id,"output":output,"is_active":active,"is_focused":false,"active_window_id":null})
}

fn hello() -> Vec<Value> {
    vec![
        json!({"Ok":"Handled"}),
        json!({"WorkspacesChanged":{"workspaces":[workspace()]}}),
        json!({"WindowsChanged":{"windows":[row()]}}),
        json!({"OverviewOpenedOrClosed":{"is_open":false}}),
        json!({"ConfigLoaded":{"failed":false}}),
        json!({"CastsChanged":{"casts":[]}}),
    ]
}

fn startup(lines: Vec<Value>) -> Option<(FocusLease, UnixStream, UnixStream)> {
    launch(lines, None)
}

fn launch(
    lines: Vec<Value>,
    sibling: Option<(i32, u64)>,
) -> Option<(FocusLease, UnixStream, UnixStream)> {
    let (e, mut source) = UnixStream::pair().unwrap();
    let (q, query) = UnixStream::pair().unwrap();
    let mut data = Vec::new();
    for event in lines {
        writeln!(data, "{event}").unwrap();
    }
    source.write_all(&data).unwrap();
    let lease = if let Some(peer) = sibling {
        FocusLease::open_private_tiled(e, q, peer, || Some(OWN))?
    } else {
        FocusLease::open(e, q, || Some(OWN))?
    };
    let mut sent = [0; 14];
    source.read_exact(&mut sent).unwrap();
    assert_eq!(&sent, b"\"EventStream\"\n");
    Some((lease, source, query))
}

fn serve(query: &mut UnixStream, window: Value) {
    writeln!(query, "{}", json!({"Ok":{"FocusedWindow":window}})).unwrap();
}

#[test]
fn reject_stale_workspace_even_with_matching_window() {
    for (field, value) in [
        ("id", json!(7)),
        ("output", Value::Null),
        ("output", json!("  ")),
        ("is_active", json!(false)),
        ("is_focused", json!(false)),
        ("active_window_id", Value::Null),
        ("active_window_id", json!(7)),
    ] {
        let mut data = hello();
        data[1]["WorkspacesChanged"]["workspaces"][0][field] = value;
        assert!(startup(data).is_none(), "{field}");
    }
}

#[test]
fn one_focus_across_outputs_and_one_active_workspace_per_output() {
    let mut data = hello();
    let spare = empty_workspace(7, "DP-1", false);
    let second = empty_workspace(8, "DP-2", true);
    data[1]["WorkspacesChanged"]["workspaces"] = json!([spare, second, workspace()]);
    let (mut lease, _events, mut query) = startup(data.clone()).unwrap();
    serve(&mut query, row());
    assert_eq!(lease.read(|| Some(OWN)), Observation::FocusedTiled);
    for (index, field, value) in [
        (0, "id", json!(6)),
        (0, "active_window_id", json!(5)),
        (0, "is_active", json!(true)),
        (1, "is_focused", json!(true)),
    ] {
        let mut bad = data.clone();
        bad[1]["WorkspacesChanged"]["workspaces"][index][field] = value;
        assert!(startup(bad).is_none(), "{field}");
    }
}

#[test]
fn workspace_round_trip_alone_revokes_lease() {
    let mut data = hello();
    data[1]["WorkspacesChanged"]["workspaces"] =
        json!([workspace(), empty_workspace(7, "DP-1", false)]);
    let (mut lease, mut events, mut query) = startup(data).unwrap();
    for id in [7, 6] {
        writeln!(
            events,
            "{}",
            json!({"WorkspaceActivated":{"id":id,"focused":true}})
        )
        .unwrap();
    }
    assert_eq!(lease.read(|| Some(OWN)), Observation::Unavailable);
    assert_eq!(lease.read(|| Some(OWN)), Observation::Unavailable);
    assert_eq!(query.read(&mut [0]).unwrap(), 0);
}

#[test]
fn repeated_reads_and_queued_focus_round_trip() {
    for keyboard in [false, true] {
        let mut data = hello();
        if keyboard {
            data.insert(3, json!({"KeyboardLayoutsChanged":{"keyboard_layouts":{}}}));
        }
        let (mut lease, mut events, mut query) = startup(data).unwrap();
        for _ in 0..2 {
            serve(&mut query, row());
            assert_eq!(lease.read(|| Some(OWN)), Observation::FocusedTiled);
            let mut sent = [0; 16];
            query.read_exact(&mut sent).unwrap();
            assert_eq!(&sent, b"\"FocusedWindow\"\n");
        }
        events
            .write_all(
                b"{\"WindowFocusChanged\":{\"id\":8}}\n{\"WindowFocusChanged\":{\"id\":5}}\n",
            )
            .unwrap();
        assert_eq!(lease.read(|| Some(OWN)), Observation::Unavailable);
        assert_eq!(lease.read(|| Some(OWN)), Observation::Unavailable);
        assert_eq!(query.read(&mut [0]).unwrap(), 0);
    }
}

#[test]
fn no_implicit_rearm_after_partial_event_eof_expiry_or_revoke() {
    for trigger in 0..6 {
        let (mut lease, mut events, _query) = startup(hello()).unwrap();
        let mut current = OWN;
        match trigger {
            0 => events.write_all(b"{").unwrap(),
            1 => drop(events),
            2 => lease.0.as_mut().unwrap().deadline = Instant::now(),
            3 => lease.revoke(),
            4 => current.grant_revision += 1,
            _ => current.workspace += 1,
        }
        assert_eq!(lease.read(|| Some(current)), Observation::Unavailable);
        assert_eq!(lease.read(|| Some(OWN)), Observation::Unavailable);
    }
}

#[test]
fn checks_revision_and_events_after_response() {
    for trigger in 0..3 {
        let (mut lease, mut events, mut query) = startup(hello()).unwrap();
        let mut reads = 0;
        let mut value = row();
        if trigger == 2 {
            value["is_floating"] = json!(true);
        }
        serve(&mut query, value);
        let r = lease.read(|| {
            reads += 1;
            if reads == 2 {
                if trigger == 0 {
                    return None;
                }
                events.write_all(b"x").unwrap();
            }
            Some(OWN)
        });
        assert_eq!(r, Observation::Unavailable);
        assert_eq!(lease.read(|| Some(OWN)), Observation::Unavailable);
    }
}

#[test]
fn reject_ambiguous_or_incomplete_initial_state_and_read_ahead() {
    for trigger in 0..10 {
        let mut data = hello();
        match trigger {
            0 => data[0] = json!({"Err":"failed"}),
            1 => data[1] = json!({"WorkspacesChanged":{"workspaces":[]}}),
            2 => data[2]["WindowsChanged"]["windows"] = json!([row(), row()]),
            3 => data[2]["WindowsChanged"]["windows"][0]["pid"] = json!(102),
            4 => data[3]["OverviewOpenedOrClosed"]["is_open"] = json!(true),
            5 => data[4]["ConfigLoaded"]["failed"] = json!(true),
            6 => data[5]["CastsChanged"]["casts"] = json!([{}]),
            7 => data.push(json!({"WindowClosed":{"id":5}})),
            8 => data[2]["WindowsChanged"]["windows"][0]["title"] = json!("x".repeat(LIMIT)),
            _ => data.swap(2, 3),
        }
        assert!(startup(data).is_none());
    }
}

#[test]
fn private_pair_requires_exact_surface_set() {
    let peers = PrivatePair {
        desktop: (102, 6),
        sibling: (103, 7),
    };
    let mut target = row();
    target["is_floating"] = json!(true);
    let mut desk = row();
    desk["pid"] = json!(102);
    desk["id"] = json!(6);
    desk["app_id"] = json!("org.tandem.Desktop");
    desk["is_focused"] = json!(false);
    let mut other = target.clone();
    other["pid"] = json!(103);
    other["id"] = json!(7);
    other["is_focused"] = json!(false);
    let all = vec![desk, target, other];
    let authorize = |rows: Vec<Value>, peers: Option<PrivatePair>| {
        let data: Vec<Window> = serde_json::from_value(json!(rows)).unwrap();
        initial_target(&data, OWN, peers.map_or(Session::Single, Session::Desktop)).map(|r| r.id)
    };
    assert_eq!(authorize(all.clone(), Some(peers)), Some(5));
    assert!(authorize(all.clone(), None).is_none());
    for i in 0..3 {
        let mut extra = all.clone();
        extra.push(all[i].clone());
        assert!(authorize(extra, Some(peers)).is_none());
        let mut missing = all.clone();
        missing.remove(i);
        assert!(authorize(missing, Some(peers)).is_none());
        for (field, value) in [
            ("pid", json!(404)),
            ("id", json!(404)),
            ("app_id", json!("other")),
            ("workspace_id", json!(11)),
            ("is_focused", json!(i != 1)),
            ("is_floating", json!(i == 0)),
        ] {
            let mut modified = all.clone();
            modified[i][field] = value;
            assert!(authorize(modified, Some(peers)).is_none());
        }
    }
    for sibling in [(101, 7), (103, 5), (102, 7), (103, 6), (-1, 7)] {
        assert!(authorize(all.clone(), Some(PrivatePair { sibling, ..peers })).is_none());
    }
}

const SIBLING: (i32, u64) = (102, 7);

fn tiled() -> Vec<Value> {
    let mut peer = row();
    peer["id"] = json!(SIBLING.1);
    peer["pid"] = json!(SIBLING.0);
    peer["is_focused"] = json!(false);
    let mut data = hello();
    data[2]["WindowsChanged"]["windows"] = json!([peer, row()]);
    data
}

#[test]
fn tiled_requires_an_explicit_exact_pair_and_owner_focus() {
    assert!(startup(tiled()).is_none());
    assert!(launch(hello(), Some(SIBLING)).is_none());
    for peer in [(101, 7), (102, 5), (100, 7), (102, 8), (-1, 7)] {
        assert!(launch(tiled(), Some(peer)).is_none());
    }
    for i in 0..2 {
        for (key, value) in [
            ("pid", json!(404)),
            ("id", json!(404)),
            ("app_id", json!("org.tandem.Desktop")),
            ("workspace_id", json!(9)),
            ("is_focused", json!(i == 0)),
            ("is_floating", json!(true)),
        ] {
            let mut data = tiled();
            data[2]["WindowsChanged"]["windows"][i][key] = value;
            assert!(launch(data, Some(SIBLING)).is_none(), "slot {i}: {key}");
        }
    }
    let mut extra = tiled();
    extra[2]["WindowsChanged"]["windows"]
        .as_array_mut()
        .unwrap()
        .push(row());
    assert!(launch(extra, Some(SIBLING)).is_none());
    let mut mixed = tiled();
    let mut other = empty_workspace(8, "DP-1", false);
    other["active_window_id"] = json!(SIBLING.1);
    mixed[1]["WorkspacesChanged"]["workspaces"] = json!([workspace(), other]);
    assert!(launch(mixed, Some(SIBLING)).is_none());
}

#[test]
fn tiled_read_never_follows_a_sibling_or_survives_a_drag() {
    for trigger in 0..4 {
        let mut data = tiled();
        if trigger % 2 == 0 {
            data[2]["WindowsChanged"]["windows"]
                .as_array_mut()
                .unwrap()
                .reverse();
        }
        let (mut lease, mut events, mut query) = launch(data, Some(SIBLING)).unwrap();
        serve(&mut query, row());
        assert_eq!(lease.read(|| Some(OWN)), Observation::FocusedTiled);
        let mut sent = [0; 16];
        query.read_exact(&mut sent).unwrap();
        assert_eq!(&sent, b"\"FocusedWindow\"\n");

        let mut response = row();
        match trigger {
            0 => events
                .write_all(b"{\"WindowLayoutsChanged\":{}}\n")
                .unwrap(),
            1 => {
                response["id"] = json!(SIBLING.1);
                response["pid"] = json!(SIBLING.0);
                serve(&mut query, response);
            }
            2 => {
                response["is_floating"] = json!(true);
                serve(&mut query, response);
            }
            _ => {} // The launcher reports that a pinned process exited.
        }
        assert_eq!(
            lease.read(|| (trigger != 3).then_some(OWN)),
            Observation::Unavailable
        );
        assert_eq!(lease.read(|| Some(OWN)), Observation::Unavailable);
    }
}
