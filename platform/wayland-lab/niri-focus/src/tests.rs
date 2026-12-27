use super::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::thread;

const GRANT: Binding = Binding {
    child_pid: 42,
    window: 61,
    workspace: 9,
    grant_revision: 11,
};

fn fixture() -> Value {
    json!({"Ok":{"FocusedWindow":{
        "id":61, "pid":42, "app_id":APP_ID, "workspace_id":9,
        "title":"/private/secret.txt", "is_focused":true, "is_floating":false,
        "layout":{"unknown":"extra secret"}, "focus_timestamp":null
    }}})
}

// Each peer checks the complete request, including any accidental second query.
fn exchange(line: Vec<u8>, after: Option<Binding>) -> Observation {
    let (client, server) = UnixStream::pair().unwrap();
    let peer = thread::spawn(move || {
        let mut reader = BufReader::new(server);
        let mut request = String::new();
        reader.read_line(&mut request).unwrap();
        assert_eq!(request, "\"FocusedWindow\"\n");
        reader.get_mut().write_all(&line).unwrap();
        reader
            .get_mut()
            .shutdown(std::net::Shutdown::Write)
            .unwrap();
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
    });
    let mut approvals = [Some(GRANT), after].into_iter();
    let value = observe(client, || approvals.next().flatten());
    peer.join().unwrap();
    value
}

fn reply(data: Value) -> Vec<u8> {
    format!("{data}\n").into_bytes()
}

#[test]
fn projects_only_focus_and_placement() {
    let mut data = fixture();
    for (floating, safe) in [(false, "focused_tiled"), (true, "focused_floating")] {
        data["Ok"]["FocusedWindow"]["is_floating"] = json!(floating);
        let value = exchange(reply(data.clone()), Some(GRANT));
        assert_eq!(serde_json::to_value(value).unwrap(), json!(safe));
    }
}

#[test]
fn filters_foreign_window_spoof_and_changed_context() {
    for (key, changed) in [
        ("app_id", json!("unrelated.app")),
        ("pid", json!(401)),
        ("pid", Value::Null),
        ("id", json!(70)),
        ("workspace_id", json!(8)),
        ("is_focused", json!(false)),
        ("is_floating", json!("no")),
    ] {
        let mut data = fixture();
        data["Ok"]["FocusedWindow"][key] = changed;
        assert_eq!(exchange(reply(data), Some(GRANT)), Observation::Unavailable);
    }
}

#[test]
fn denied_before_request_writes_nothing() {
    let (client, mut server) = UnixStream::pair().unwrap();
    assert_eq!(observe(client, || None), Observation::Unavailable);
    assert_eq!(server.read(&mut [0]).unwrap(), 0);
}

#[test]
fn rechecks_grant_after_the_response() {
    for next in [
        None,
        Some(Binding {
            grant_revision: 12,
            ..GRANT
        }),
    ] {
        assert_eq!(exchange(reply(fixture()), next), Observation::Unavailable);
    }
}

#[test]
fn rejects_partial_wrong_oversized_and_duplicate_data_without_error_text() {
    let repeated = format!("{}\n", fixture()).replace("\"pid\":42", "\"pid\":9,\"pid\":42");
    for data in [
        reply(json!({"Err":"/private/failure.txt"})),
        reply(json!({"Ok":{"Windows":[fixture()]}})),
        reply(json!({"Ok":{"FocusedWindow":null}})),
        fixture().to_string().into_bytes(),
        repeated.into_bytes(),
        vec![b' '; LIMIT],
    ] {
        let value = exchange(data, Some(GRANT));
        assert_eq!(serde_json::to_value(value).unwrap(), json!("unavailable"));
    }
}

#[test]
fn accepts_nonblocking_handoff_and_waits_for_the_reply() {
    let (client, mut server) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let sender = thread::spawn(move || {
        let mut request = String::new();
        BufReader::new(&server).read_line(&mut request).unwrap();
        assert_eq!(request, "\"FocusedWindow\"\n");
        thread::sleep(Duration::from_millis(30));
        server.write_all(&reply(fixture())).unwrap();
    });
    assert_eq!(observe(client, || Some(GRANT)), Observation::FocusedTiled);
    sender.join().unwrap();
}

#[test]
fn silent_peer_times_out() {
    let (client, _server) = UnixStream::pair().unwrap();
    let started = Instant::now();
    assert_eq!(observe(client, || Some(GRANT)), Observation::Unavailable);
    assert!((WAIT / 2..Duration::from_secs(3)).contains(&started.elapsed()));
}
