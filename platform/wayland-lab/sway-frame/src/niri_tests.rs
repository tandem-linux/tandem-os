//! No compositor, display, user files or real application handles.
use super::*;
use std::io::{BufRead, BufReader};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::process::{Command, Stdio};

const IDS: Identity = Identity {
    viewer: 70,
    desktop: 80,
    home: 3,
    shelf: 4,
    screen: Screen::Normal,
};
const RECT: Rect = Rect {
    i: 165,
    j: 100,
    w: 908,
    h: 580,
};

fn fixture(viewer: i32, desk: i32) -> (Value, Value) {
    let spaces = json!([
        {"id":3,"name":"TandemDesk","output":"lab","is_active":true,"is_focused":true},
        {"id":4,"name":"TandemShelf","output":"lab","is_active":false,"is_focused":false}
    ]);
    let windows = json!([
        {"pid":viewer,"id":70,"workspace_id":3,"app_id":"org.tandem.LabOwn",
         "is_floating":true,"is_focused":true,"title":"same",
         "layout":{"tile_pos_in_workspace_view":[162.1,98.0],"window_offset_in_tile":[3,2],"window_size":[908,580]}},
        {"pid":desk,"id":80,"workspace_id":3,"app_id":"org.tandem.Desktop",
         "is_floating":false,"is_focused":false,"layout":{"window_size":[1440,900]}}
    ]);
    (spaces, windows)
}

#[test]
fn same_app_id_and_title_do_not_select_the_sibling() {
    let (mut spaces, mut windows) = fixture(100, 101);
    let mut twin = windows[0].clone();
    twin["pid"] = json!(102);
    twin["id"] = json!(71);
    twin["is_focused"] = json!(false);
    windows.as_array_mut().unwrap().insert(0, twin);
    spaces.as_array_mut().unwrap().reverse();
    let s = Snapshot::parse(&spaces, &windows, 100, 101, Screen::Normal).unwrap();
    assert_eq!(s.id, IDS);
    assert_eq!(s.geom, RECT);
    assert!(s.viewer_focus && !s.desktop_focus && !s.hidden);
    assert!(
        !Snapshot::parse(&spaces, &windows, 102, 101, Screen::Normal)
            .unwrap()
            .permits(false, b'M')
    );
    assert!(Snapshot::parse(&spaces, &windows, 99, 101, Screen::Normal).is_err());
    assert!(Snapshot::parse(&spaces, &windows, 101, 100, Screen::Normal).is_err());
    for index in [1, 2] {
        let mut copy = windows.clone();
        copy.as_array_mut().unwrap().push(windows[index].clone());
        assert!(Snapshot::parse(&spaces, &copy, 100, 101, Screen::Normal).is_err());
    }
    for index in [0, 1] {
        let mut copy = spaces.clone();
        copy.as_array_mut().unwrap().push(spaces[index].clone());
        assert!(Snapshot::parse(&copy, &windows, 100, 101, Screen::Normal).is_err());
    }
}

#[test]
fn malformed_or_out_of_scope_snapshot_is_refused() {
    let (spaces, windows) = fixture(100, 101);
    for (pointer, bad) in [
        ("/0/name", json!("TandemDesk extra")),
        ("/1/name", json!("other")),
        ("/0/is_active", json!(false)),
        ("/0/is_focused", json!(false)),
        ("/1/is_active", json!(true)),
        ("/1/is_focused", json!(true)),
        ("/0/output", Value::Null),
        ("/1/output", json!("elsewhere")),
        ("/1/id", json!(3)),
        ("/0/id", json!(-1)),
    ] {
        let mut copy = spaces.clone();
        *copy.pointer_mut(pointer).unwrap() = bad;
        assert!(
            Snapshot::parse(&copy, &windows, 100, 101, Screen::Normal).is_err(),
            "{pointer}"
        );
    }
    for (pointer, bad) in [
        ("/0/id", json!(80)),
        ("/1/id", json!("80")),
        ("/0/pid", json!("100")),
        ("/0/app_id", json!("other")),
        ("/1/app_id", json!("other")),
        ("/0/workspace_id", json!(8)),
        ("/1/workspace_id", json!(4)),
        ("/0/workspace_id", json!(4)), // hidden but focused
        ("/0/is_floating", json!(false)),
        ("/1/is_floating", json!(true)),
        ("/0/is_focused", Value::Null),
        ("/1/is_focused", json!(true)),
        ("/1/layout/window_size", json!([1440, 899])),
        ("/0/layout/window_size", json!([0, 580])),
        ("/0/layout/window_size", json!([1441, 580])),
        ("/0/layout/window_size", json!([908, 901])),
        ("/0/layout/window_offset_in_tile", json!([1])),
        ("/0/layout/tile_pos_in_workspace_view", json!([4097, 2])),
    ] {
        let mut copy = windows.clone();
        *copy.pointer_mut(pointer).unwrap() = bad;
        assert!(
            Snapshot::parse(&spaces, &copy, 100, 101, Screen::Normal).is_err(),
            "{pointer}"
        );
    }
    assert!(Snapshot::parse(&Value::Null, &windows, 100, 101, Screen::Normal).is_err());
    assert!(Snapshot::parse(&spaces, &json!({}), 100, 101, Screen::Normal).is_err());
}

#[test]
fn every_byte_is_checked_for_each_sender_and_reachable_focus_state() {
    // All five valid states, including a sibling holding focus while
    // the viewer is hidden. Only the listed endpoint can initiate an action.
    for (hidden, viewer, desktop, bar_ops, dock_ops) in [
        (false, true, false, "MZ", ""),
        (false, false, true, "", "F"),
        (false, false, false, "", ""),
        (true, false, true, "", "R"),
        (true, false, false, "", ""),
    ] {
        let (spaces, mut windows) = fixture(100, 101);
        windows[0]["workspace_id"] = json!(if hidden { 4 } else { 3 });
        windows[0]["is_focused"] = json!(viewer);
        windows[1]["is_focused"] = json!(desktop);
        let s = Snapshot::parse(&spaces, &windows, 100, 101, Screen::Normal).unwrap();
        for (dock, allowed) in [(false, bar_ops), (true, dock_ops)] {
            for op in u8::MIN..=u8::MAX {
                assert_eq!(
                    s.permits(dock, op),
                    allowed.as_bytes().contains(&op),
                    "hidden={hidden} viewer={viewer} desktop={desktop} dock={dock} op={op}"
                );
            }
        }
    }
}

fn compact(windows: &mut Value) {
    // Viewer origin (165, 100), exactly touching the bottom and right edges.
    windows[0]["layout"]["window_size"] = json!([859, 440]);
    windows[1]["layout"]["window_size"] = json!([1024, 540]);
}

#[test]
fn compact_mode_is_explicit_and_bounds_both_windows() {
    assert_eq!(Screen::from_flag(None).unwrap(), Screen::Normal);
    assert_eq!(
        Screen::from_flag(Some("1".as_ref())).unwrap(),
        Screen::CompactMenu
    );
    for value in ["", "01", "true", "1 ", "1024x540"] {
        assert!(Screen::from_flag(Some(value.as_ref())).is_err());
    }
    let (spaces, mut windows) = fixture(100, 101);
    compact(&mut windows);
    let parse = |rows: &Value| Snapshot::parse(&spaces, rows, 100, 101, Screen::CompactMenu);
    assert!(parse(&windows).is_ok());
    assert!(Snapshot::parse(&spaces, &windows, 100, 101, Screen::Normal).is_err());
    for (pointer, value) in [
        ("/1/layout/window_size", json!([1440, 900])),
        ("/1/layout/window_size", json!([1024, 539])),
        ("/0/layout/window_size", json!([1025, 400])),
        ("/0/layout/window_size", json!([859, 541])),
        ("/0/layout/window_size", json!([0, 440])),
        ("/0/layout/window_size", json!([859.25, 440])),
        ("/0/layout/window_size", json!([860, 440])),
        ("/0/layout/window_size", json!([859, 441])),
        ("/0/layout/tile_pos_in_workspace_view", json!([-4, 10])),
        ("/0/layout/tile_pos_in_workspace_view", json!([1, -3])),
    ] {
        let mut changed = windows.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        assert!(parse(&changed).is_err(), "{pointer}");
    }
    windows[0]["is_focused"] = json!(false);
    windows[0]["workspace_id"] = json!(4);
    assert!(parse(&windows).is_err());
}

#[test]
fn compact_only_permits_a_desktop_focus_switch() {
    let (spaces, mut windows) = fixture(100, 101);
    compact(&mut windows);
    for (viewer, desktop) in [(true, false), (false, false), (false, true)] {
        windows[0]["is_focused"] = json!(viewer);
        windows[1]["is_focused"] = json!(desktop);
        let state = Snapshot::parse(&spaces, &windows, 100, 101, Screen::CompactMenu).unwrap();
        for dock in [false, true] {
            for op in u8::MIN..=u8::MAX {
                assert_eq!(state.permits(dock, op), dock && desktop && op == b'F');
            }
        }
    }
    with_peer(
        |_, _| vec![],
        |b| {
            b.id.screen = Screen::CompactMenu;
            assert!(b.move_to(true).is_err() && b.move_to(false).is_err());
            assert!(b.resize(ZOOM).is_err());
            assert!(
                b.resize(Rect {
                    w: 600,
                    h: 300,
                    ..RECT
                })
                .is_err()
            );
        },
    );
}

#[test]
fn probes_and_snapshots_never_drift_to_the_other_screen_mode() {
    for screen in [Screen::Normal, Screen::CompactMenu] {
        with_peer(
            |spaces, mut windows| {
                windows[0]["is_focused"] = json!(false);
                windows[1]["is_focused"] = json!(true);
                let mut small = windows.clone();
                compact(&mut small);
                let (valid, wrong) = if screen == Screen::Normal {
                    (&windows, &small)
                } else {
                    (&small, &windows)
                };
                let mut script = snapshot(&spaces, valid);
                for frame in [valid, wrong] {
                    script.push((json!("FocusedWindow"), json!({"FocusedWindow":frame[1]})));
                }
                script.extend(snapshot(&spaces, wrong));
                script
            },
            |b| {
                b.id.screen = screen;
                assert!(b.read().unwrap().desktop_focus);
                controls(b, |b, bar, dock| {
                    for expected in *b"+!" {
                        b.menu_probe(true).unwrap();
                        assert_eq!(receive(dock).unwrap(), expected);
                        assert!(receive(bar).is_err());
                    }
                });
                assert!(b.read().is_err());
            },
        );
    }
}

fn response(bytes: &[u8]) -> Result<Value> {
    let (left, mut right) = UnixStream::pair().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let mut request = [0; 10];
            right.read_exact(&mut request).unwrap();
            assert_eq!(&request, b"\"Windows\"\n");
            right.write_all(bytes).unwrap();
            right.shutdown(Shutdown::Write).unwrap();
        });
        Ipc(left).call(json!("Windows"))
    })
}

#[test]
fn ipc_rejects_bad_envelopes_empty_and_unterminated_frames() {
    for bytes in [
        &b""[..],
        b"\n",
        b"{",
        b"{\"Ok\":",
        b"{\"Ok\":0}",
        b"[]\n",
        b"{\"Err\":\"no\"}\n",
        b"{\"Ok\":0,\"Err\":1}\n",
        b"{\"Ok\":0}\n{\"Ok\":1}\n",
        b"{\"Ok\":0}\n!",
        b"\xff\n",
    ] {
        assert!(response(bytes).is_err());
    }
}

#[test]
fn ipc_limit_includes_the_newline_even_across_multiple_reads() {
    fn padded(size: usize) -> Vec<u8> {
        let mut buf = b"{\"Ok\":\"Handled\"}".to_vec();
        buf.resize(size - 1, b' ');
        buf.push(b'\n');
        buf
    }
    assert_eq!(response(&padded(131072)).unwrap(), "Handled");
    assert!(response(&padded(131073)).is_err());
}

fn packet_pair() -> [OwnedFd; 2] {
    let mut fds = [-1; 2];
    // Match the packet framing of the two Qt endpoints, not the IPC stream.
    assert_eq!(
        unsafe {
            libc::socketpair(
                libc::AF_UNIX,
                libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                0,
                fds.as_mut_ptr(),
            )
        },
        0
    );
    fds.map(|fd| unsafe { OwnedFd::from_raw_fd(fd) })
}

#[test]
fn control_channel_never_treats_a_truncated_packet_as_a_single_action() {
    let [left, right] = packet_pair();
    let (tx, rx) = (left.as_raw_fd(), right.as_raw_fd());
    for bytes in [&b""[..], b"MZ", &[b'F'; 1024]] {
        assert_eq!(
            unsafe { libc::send(tx, bytes.as_ptr().cast(), bytes.len(), libc::MSG_NOSIGNAL) },
            bytes.len() as isize
        );
        assert!(receive(rx).is_err());
        send(tx, b'R').unwrap();
        assert_eq!(receive(rx).unwrap(), b'R');
    }
    drop(left);
    assert!(receive(rx).is_err());
}

#[test]
fn only_handled_is_an_action_acknowledgment() {
    for (v, accept) in [
        (json!("Handled"), true),
        (json!(true), false),
        (json!({"Handled":true}), false),
    ] {
        let (left, mut right) = UnixStream::pair().unwrap();
        writeln!(right, "{}", json!({"Ok":v})).unwrap();
        assert_eq!(
            Ipc(left).action(json!({"FocusWindow":{"id":70}})).is_ok(),
            accept
        );
    }
}

// Bind the test process and a disposable pipe reader via genuine Linux pidfds.
// No privileges, named endpoints, desktop IPC or real window data are needed.
fn pin(pid: i32) -> OwnedFd {
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32;
    assert!(fd >= 0, "pidfd_open: {}", io::Error::last_os_error());
    unsafe { OwnedFd::from_raw_fd(fd) }
}

type Script = Vec<(Value, Value)>;

fn with_bound(test: impl FnOnce(Bound, UnixStream, Value, Value)) {
    let viewer = std::process::id() as i32;
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let desk = child.id() as i32;
    let vp = pin(viewer);
    let dp = pin(desk);
    let (client, server) = UnixStream::pair().unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let h = Handles {
        ipc: client.as_raw_fd(),
        bar: -1,
        dock: -1,
        vp: vp.as_raw_fd(),
        dp: dp.as_raw_fd(),
        viewer,
        desk,
        theme: 0,
    };
    let bound = Bound {
        id: IDS,
        h,
        conn: Ipc(client),
        menu: MenuRoute::Shared,
    };
    let (spaces, windows) = fixture(viewer, desk);
    test(bound, server, spaces, windows);
    assert!(child.wait().unwrap().success());
}

fn with_peer(make_script: impl FnOnce(Value, Value) -> Script, test: impl FnOnce(&mut Bound)) {
    with_bound(|mut bound, server, spaces, windows| {
        let expected = make_script(spaces, windows);
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let mut reader = BufReader::new(server);
                let mut line = String::new();
                for (request, reply) in expected {
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), request);
                    writeln!(reader.get_mut(), "{}", json!({"Ok":reply})).unwrap();
                    line.clear();
                }
                // No extra reads, retry on a different surface, or stray actions.
                assert_eq!(reader.read_line(&mut line).unwrap(), 0);
            });
            test(&mut bound);
            drop(bound);
        });
    });
}

fn snapshot(spaces: &Value, windows: &Value) -> Script {
    vec![
        (json!("Workspaces"), json!({"Workspaces":spaces})),
        (json!("Windows"), json!({"Windows":windows})),
    ]
}

fn controls(b: &mut Bound, test: impl FnOnce(&mut Bound, i32, i32)) {
    let [bar, viewer] = packet_pair();
    let [dock, desktop] = packet_pair();
    b.h.bar = bar.as_raw_fd();
    b.h.dock = dock.as_raw_fd();
    test(b, viewer.as_raw_fd(), desktop.as_raw_fd());
}

#[test]
fn menu_probe_only_discloses_matching_focused_tiled_desktop_to_dock() {
    let cases = [
        ("id", json!(81)),
        ("pid", json!(-1)),
        ("app_id", json!("org.tandem.LabOwn")),
        ("is_focused", json!(false)),
        ("workspace_id", json!(4)),
        ("is_floating", json!(true)),
        ("is_floating", Value::Null),
        ("is_focused", json!(1)),
        ("id", json!("80")),
    ];
    let mut replies = vec![b'+'];
    replies.extend(vec![b'!'; cases.len() + 4]);
    replies.push(b'+');
    with_peer(
        |_, windows| {
            let mut desktop = windows[1].clone();
            desktop["is_focused"] = json!(true);
            desktop["title"] = json!("fixture title, never returned");
            let answer = json!({"FocusedWindow":desktop});
            let mut frames = vec![answer.clone()];
            for (key, value) in cases {
                let mut wrong = desktop.clone();
                wrong[key] = value;
                frames.push(json!({"FocusedWindow":wrong}));
            }
            frames.extend([
                json!({"FocusedWindow":null}),
                json!({"FocusedWindow":windows[0]}),
                json!({"Windows":[desktop]}),
                json!({"FocusedWindow":desktop,"Windows":[]}),
                answer,
            ]);
            frames
                .into_iter()
                .map(|response| (json!("FocusedWindow"), response))
                .collect()
        },
        |b| {
            controls(b, |b, bar, dock| {
                b.menu_probe(false).unwrap();
                assert!(receive(bar).is_err() && receive(dock).is_err());
                for expected in replies {
                    b.menu_probe(true).unwrap();
                    assert_eq!(receive(dock).unwrap(), expected);
                    assert!(receive(dock).is_err() && receive(bar).is_err());
                }
            })
        },
    );
}

#[test]
fn broken_focus_stream_or_mismatched_pidfd_denies_before_abort() {
    with_peer(
        |_, _| vec![],
        |b| {
            controls(b, |b, bar, dock| {
                std::mem::swap(&mut b.h.vp, &mut b.h.dp);
                assert!(b.menu_probe(true).is_err());
                assert_eq!(receive(dock).unwrap(), b'!');
                assert!(receive(bar).is_err());
                std::mem::swap(&mut b.h.vp, &mut b.h.dp);
                let (left, mut right) = UnixStream::pair().unwrap();
                b.conn = Ipc(left);
                right.write_all(b"{\"Ok\":{\"FocusedWindow\":").unwrap();
                right.shutdown(Shutdown::Write).unwrap();
                assert!(b.menu_probe(true).is_err());
                assert_eq!(receive(dock).unwrap(), b'!');
                assert!(receive(bar).is_err());
            })
        },
    );
}

#[test]
fn menu_fd_rejects_reserved_roles_wrong_type_and_duplicates() {
    with_bound(|mut b, _server, _, _| {
        let (menu, _other) = UnixStream::pair().unwrap();
        let alias = b.conn.0.try_clone().unwrap();
        // The mock's primary peer is this test process, also used as the
        // viewer by with_bound. A compositor must be a distinct role.
        assert!(MenuRoute::validate(&b.h, menu.as_raw_fd()).is_err());
        b.h.viewer = b.h.desk + 1;
        controls(&mut b, |b, bar, dock| {
            assert!(MenuRoute::validate(&b.h, menu.as_raw_fd()).is_ok());
            for fd in [
                -1,
                0,
                1,
                2,
                b.h.ipc,
                b.h.bar,
                b.h.dock,
                b.h.vp,
                b.h.dp,
                bar,
                dock,
                alias.as_raw_fd(),
            ] {
                assert!(MenuRoute::validate(&b.h, fd).is_err(), "fd {fd}");
            }
        });
    });
}

#[test]
fn dedicated_menu_drops_unsolicited_or_late_lines_without_a_primary_request() {
    with_peer(
        |_, _| vec![],
        |b| {
            let (client, mut peer) = UnixStream::pair().unwrap();
            b.menu = MenuRoute::Dedicated(Ipc(client));
            let mut desktop = fixture(b.h.viewer, b.h.desk).1[1].clone();
            desktop["is_focused"] = json!(true);
            writeln!(peer, "{}", json!({"Ok":{"FocusedWindow":desktop}})).unwrap();
            controls(b, |b, bar, dock| {
                for _ in 0..2 {
                    b.menu_probe(true).unwrap();
                    assert_eq!(receive(dock).unwrap(), b'!');
                    assert!(receive(bar).is_err());
                }
            });
            assert!(matches!(b.menu, MenuRoute::Failed));
        },
    );
}

#[test]
fn dedicated_menu_failure_keeps_actions_on_the_revalidated_primary_stream() {
    for fault in ["timeout", "truncated", "malformed"] {
        with_peer(
            |spaces, mut windows| {
                let mut steps = snapshot(&spaces, &windows);
                windows[0]["is_focused"] = json!(false);
                windows[1]["is_focused"] = json!(true);
                steps.extend(snapshot(&spaces, &windows));
                steps.push((
                    json!({"Action":{"FocusWindow":{"id":70}}}),
                    json!("Handled"),
                ));
                windows[0]["is_focused"] = json!(true);
                windows[1]["is_focused"] = json!(false);
                steps.extend(snapshot(&spaces, &windows));
                steps.extend(snapshot(&spaces, &windows));
                steps
            },
            |b| {
                let (client, mut peer) = UnixStream::pair().unwrap();
                peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                b.menu = MenuRoute::Dedicated(Ipc(client));
                let mut desktop = fixture(b.h.viewer, b.h.desk).1[1].clone();
                desktop["is_focused"] = json!(true);
                let answer = json!({"Ok":{"FocusedWindow":desktop}});
                let [bar, viewer] = packet_pair();
                let [dock, desk] = packet_pair();
                b.h.bar = bar.as_raw_fd();
                b.h.dock = dock.as_raw_fd();
                std::thread::scope(|scope| {
                    scope.spawn(move || {
                        let mut bytes = [0; 16];
                        peer.read_exact(&mut bytes).unwrap();
                        assert_eq!(&bytes, b"\"FocusedWindow\"\n");
                        writeln!(peer, "{answer}").unwrap();
                        peer.read_exact(&mut bytes).unwrap();
                        assert_eq!(&bytes, b"\"FocusedWindow\"\n");
                        match fault {
                            "truncated" => {
                                peer.write_all(b"{\"Ok\":").unwrap();
                                peer.shutdown(Shutdown::Write).unwrap();
                            }
                            "malformed" => peer.write_all(b"not-json\n").unwrap(),
                            _ => {} // Hold the reply until the adapter's timeout.
                        }
                        assert_eq!(peer.read(&mut bytes).unwrap(), 0);
                        if fault == "timeout" {
                            assert!(writeln!(peer, "{answer}").is_err());
                        }
                    });
                    scope.spawn(move || {
                        assert_eq!(packet(&viewer), b'N');
                        assert_eq!(packet(&desk), b'N');
                        for expected in *b"+!!" {
                            send(desk.as_raw_fd(), b'?').unwrap();
                            assert_eq!(packet(&desk), expected);
                            assert!(receive(viewer.as_raw_fd()).is_err());
                        }
                        send(desk.as_raw_fd(), b'F').unwrap();
                        assert_eq!(packet(&viewer), b'N');
                        assert_eq!(packet(&desk), b'N');
                    });
                    b.run().unwrap();
                });
                assert!(matches!(b.menu, MenuRoute::Failed));
            },
        );
    }
}

#[test]
fn rebind_of_either_window_or_workspace_stops_before_dispatch() {
    for field in ["viewer", "desktop", "home", "shelf"] {
        with_peer(
            |mut spaces, mut windows| {
                match field {
                    "viewer" => windows[0]["id"] = json!(71),
                    "desktop" => windows[1]["id"] = json!(81),
                    "home" => {
                        spaces[0]["id"] = json!(17);
                        windows[0]["workspace_id"] = json!(17);
                        windows[1]["workspace_id"] = json!(17);
                    }
                    "shelf" => spaces[1]["id"] = json!(18),
                    _ => unreachable!(),
                }
                // Each replacement is valid in isolation, but was never bound.
                assert!(
                    Snapshot::parse(
                        &spaces,
                        &windows,
                        windows[0]["pid"].as_i64().unwrap() as i32,
                        windows[1]["pid"].as_i64().unwrap() as i32,
                        Screen::Normal,
                    )
                    .is_ok()
                );
                snapshot(&spaces, &windows)
            },
            |b| assert!(b.read().is_err(), "{field}"),
        );
    }
}

#[test]
fn pins_must_match_even_when_both_processes_are_alive() {
    with_peer(
        |_, _| vec![],
        |b| {
            assert!(b.h.alive().is_ok());
            std::mem::swap(&mut b.h.vp, &mut b.h.dp);
            assert!(b.read().is_err());
        },
    );
}

#[test]
fn focus_waits_for_the_pinned_viewer_without_resending_the_action() {
    with_peer(
        |spaces, mut windows| {
            let mut steps = vec![(
                json!({"Action":{"FocusWindow":{"id":70}}}),
                json!("Handled"),
            )];
            windows[0]["is_focused"] = json!(false);
            windows[1]["is_focused"] = json!(true);
            steps.extend(snapshot(&spaces, &windows));
            windows[0]["is_focused"] = json!(true);
            windows[1]["is_focused"] = json!(false);
            steps.extend(snapshot(&spaces, &windows));
            steps
        },
        |b| b.focus().unwrap(),
    );
}

#[test]
fn move_and_focus_target_only_the_pinned_window_and_spaces() {
    with_peer(
        |spaces, mut windows| {
            let mut steps = vec![];
            for reference in [4, 3] {
                steps.push((
                    json!({"Action":{"MoveWindowToWorkspace":{
                "window_id":70,"reference":{"Id":reference},"focus":false}}}),
                    json!("Handled"),
                ));
                windows[0]["workspace_id"] = json!(reference);
                windows[0]["is_focused"] = json!(false);
                windows[1]["is_focused"] = json!(true);
                steps.extend(snapshot(&spaces, &windows));
            }
            steps.push((
                json!({"Action":{"FocusWindow":{"id":70}}}),
                json!("Handled"),
            ));
            windows[0]["is_focused"] = json!(true);
            windows[1]["is_focused"] = json!(false);
            steps.extend(snapshot(&spaces, &windows));
            steps
        },
        |b| {
            assert!(b.move_to(true).unwrap().hidden);
            assert!(!b.move_to(false).unwrap().hidden);
            b.focus().unwrap();
        },
    );
}

fn resize_script(steps: &mut Script, spaces: &Value, windows: &mut Value, target: Rect) {
    for (key, index, value) in [
        ("SetWindowWidth", 0, target.w),
        ("SetWindowHeight", 1, target.h),
    ] {
        steps.extend(snapshot(spaces, windows));
        steps.push((
            json!({"Action":{(key):{"id":70,"change":{"SetFixed":value}}}}),
            json!("Handled"),
        ));
        windows[0]["layout"]["window_size"][index] = json!(value);
        steps.extend(snapshot(spaces, windows));
    }
    steps.extend(snapshot(spaces, windows));
    steps.push((json!({"Action":{"MoveFloatingWindow":{"id":70,"x":{"SetFixed":target.i},"y":{"SetFixed":target.j}}}}),json!("Handled")));
    windows[0]["layout"]["tile_pos_in_workspace_view"] = json!([target.i - 3, target.j - 2]);
    steps.extend(snapshot(spaces, windows));
}

const ZOOM: Rect = Rect {
    i: 12,
    j: 48,
    w: 1416,
    h: 736,
};

#[test]
fn zoom_uses_only_absolute_geometry_on_the_bound_viewer() {
    with_peer(
        |spaces, mut windows| {
            let mut steps = vec![];
            resize_script(&mut steps, &spaces, &mut windows, ZOOM);
            steps
        },
        |b| b.resize(ZOOM).unwrap(),
    );
}

fn packet(fd: &OwnedFd) -> u8 {
    let mut interest = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    assert_eq!(unsafe { libc::poll(&mut interest, 1, 1800) }, 1);
    receive(fd.as_raw_fd()).unwrap()
}

#[test]
fn dock_queries_do_not_starve_hidden_viewer_watchdog() {
    with_bound(|mut b, server, spaces, mut windows| {
        let [bar, viewer] = packet_pair();
        let [dock, desktop] = packet_pair();
        b.h.bar = bar.as_raw_fd();
        b.h.dock = dock.as_raw_fd();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let mut reader = BufReader::new(server);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() != 0 {
                    let request = serde_json::from_str::<Value>(&line).unwrap();
                    let response = match request.as_str() {
                        Some("Workspaces") => json!({"Workspaces":spaces}),
                        Some("Windows") => json!({"Windows":windows}),
                        Some("FocusedWindow") => json!({"FocusedWindow":null}),
                        _ => {
                            assert_eq!(windows[0]["workspace_id"], 3);
                            assert_eq!(
                                request,
                                json!({"Action":{"MoveWindowToWorkspace":{
                                "window_id":70,"reference":{"Id":4},"focus":false}}})
                            );
                            windows[0]["workspace_id"] = json!(4);
                            windows[0]["is_focused"] = json!(false);
                            json!("Handled")
                        }
                    };
                    writeln!(reader.get_mut(), "{}", json!({"Ok":response})).unwrap();
                    line.clear();
                }
            });
            scope.spawn(move || {
                assert_eq!(packet(&viewer), b'N');
                assert_eq!(packet(&desktop), b'N');
                send(viewer.as_raw_fd(), b'M').unwrap();
                assert_eq!(packet(&viewer), b'M');
                assert_eq!(packet(&desktop), b'M');
                for _ in 0..18 {
                    send(desktop.as_raw_fd(), b'?').unwrap();
                    assert_eq!(packet(&desktop), b'!');
                    let mut p = libc::pollfd {
                        fd: viewer.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    if unsafe { libc::poll(&mut p, 1, 100) } == 1 {
                        assert_eq!(packet(&viewer), b'M');
                        return;
                    }
                }
                panic!("Dock traffic suppressed hidden heartbeat");
            });
            b.run().unwrap();
            drop(b);
        });
    })
}

#[test]
fn menu_packets_cannot_ack_a_viewer_action_or_erase_restore_geometry() {
    with_peer(
        |spaces, mut windows| {
            let mut steps = snapshot(&spaces, &windows);
            for goal in [ZOOM, RECT] {
                steps.extend(snapshot(&spaces, &windows));
                resize_script(&mut steps, &spaces, &mut windows, goal);
                steps.extend(snapshot(&spaces, &windows));
                if goal == ZOOM {
                    let mut desktop = windows[1].clone();
                    desktop["is_focused"] = json!(true);
                    for focused in [desktop, Value::Null] {
                        steps.push((json!("FocusedWindow"), json!({"FocusedWindow":focused})));
                    }
                }
            }
            steps
        },
        |b| {
            let [bar, viewer] = packet_pair();
            let [dock, desktop] = packet_pair();
            b.h.bar = bar.as_raw_fd();
            b.h.dock = dock.as_raw_fd();
            std::thread::scope(|scope| {
                scope.spawn(move || {
                    for (step, expected) in b"NZN".iter().copied().enumerate() {
                        assert_eq!(packet(&viewer), expected);
                        assert_eq!(packet(&desktop), expected);
                        if expected == b'Z' {
                            for reply in *b"+!" {
                                send(desktop.as_raw_fd(), b'?').unwrap();
                                assert_eq!(packet(&desktop), reply);
                                assert!(receive(viewer.as_raw_fd()).is_err());
                            }
                            send(viewer.as_raw_fd(), b'?').unwrap();
                            send(viewer.as_raw_fd(), b'Z').unwrap();
                        } else if step == 0 {
                            send(viewer.as_raw_fd(), b'Z').unwrap();
                        }
                    }
                });
                b.run().unwrap();
            });
        },
    );
}

#[test]
fn focus_loss_stops_resize_before_second_action() {
    with_peer(
        |spaces, mut windows| {
            let mut steps = snapshot(&spaces, &windows);
            steps.push((
                json!({"Action":{"SetWindowWidth":{"id":70,"change":{"SetFixed":1000}}}}),
                json!("Handled"),
            ));
            windows[0]["layout"]["window_size"][0] = json!(1000);
            steps.extend(snapshot(&spaces, &windows));
            windows[0]["is_focused"] = json!(false);
            steps.extend(snapshot(&spaces, &windows));
            steps
        },
        |b| assert!(b.resize(Rect { w: 1000, ..RECT }).is_err()),
    );
}

#[test]
fn resize_outside_the_private_output_never_opens_an_ipc_transaction() {
    with_peer(
        |_, _| vec![],
        |b| {
            for target in [
                Rect { i: -1, ..RECT },
                Rect { j: -1, ..RECT },
                Rect { i: 533, ..RECT },
                Rect { j: 321, ..RECT },
            ] {
                assert!(b.resize(target).is_err());
            }
            assert!(
                Rect {
                    i: 532,
                    j: 320,
                    ..RECT
                }
                .fits(Screen::Normal)
            );
        },
    );
}
