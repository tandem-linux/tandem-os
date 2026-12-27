use super::*;
use serde_json::json;
fn example() -> Value {
    let r = json!({"x":0,"y":0,"width":1440,"height":900});
    json!({"type":"workspace","name":"1","id":3,
        "floating_nodes":[{"pid":100,"id":7,"app_id":"org.tandem.LabOwn","shell":"xdg_shell","visible":true,"focused":true,"fullscreen_mode":0,
            "rect":{"x":232,"y":114,"width":920,"height":534}}],
        "nodes":[{"pid":101,"id":8,"app_id":"org.tandem.Desktop","shell":"xdg_shell","visible":true,"focused":false,"fullscreen_mode":0,"rect":r}]})
}
#[test]
fn foreign_surface_or_rebind_refused() {
    let src = example();
    let p = Pair::bind(&src, 100, 101, false).unwrap();
    for (k, v) in [
        ("pid", json!(99)),
        ("id", json!(66)),
        ("app_id", json!("foreign")),
        ("focused", json!(false)),
        ("visible", json!(false)),
        ("fullscreen_mode", json!(1)),
    ] {
        let mut tree = src.clone();
        tree["floating_nodes"][0][k] = v;
        assert!(p.inspect(&tree, false).is_err());
    }
    let mut twin = src.clone();
    twin["nodes"]
        .as_array_mut()
        .unwrap()
        .push(src["floating_nodes"][0].clone());
    assert!(p.inspect(&twin, false).is_err());
    let mut group = src.clone();
    group["floating_nodes"][0] = json!({"type":"con","nodes":[src["floating_nodes"][0].clone()]});
    assert!(p.inspect(&group, false).is_err());
    let mut parent = src.clone();
    parent["floating_nodes"][0]["nodes"] = json!([{"type":"con"}]);
    assert!(p.inspect(&parent, false).is_err());
}
#[test]
fn no_workspace_escape_or_command_injection() {
    for v in [
        json!("1; kill"),
        json!("-1"),
        json!("1: desk"),
        json!("0"),
        json!("1000"),
    ] {
        let mut tree = example();
        tree["name"] = v;
        assert!(Pair::bind(&tree, 100, 101, true).is_err());
    }
    let mut tree = example();
    tree["floating_nodes"][0]["rect"]["x"] = json!(1024);
    assert!(Pair::bind(&tree, 100, 101, true).is_err());
}
#[test]
fn no_control_across_roles() {
    let tree = example();
    let pair = Pair::bind(&tree, 100, 101, true).unwrap();
    for hidden in [true, false] {
        for dock in [true, false] {
            for op in 0..=255 {
                let l = Layout {
                    current: pair.zoom,
                    original: None,
                    hidden,
                };
                let allowed = matches!(
                    (dock, hidden, op),
                    (true, true, b'R') | (true, false, b'F') | (false, false, b'M' | b'Z')
                );
                assert_eq!(l.step(dock, op, pair.zoom, 1).is_some(), allowed);
            }
        }
    }
}
#[test]
fn minimize_does_not_erase_pre_zoom_geometry() {
    let tree = example();
    let pair = Pair::bind(&tree, 100, 101, false).unwrap();
    let first = Layout {
        current: pair.inspect(&tree, false).unwrap().unwrap(),
        original: None,
        hidden: false,
    };
    let mut l = first;
    for (op, state) in [
        (b'Z', b'Z'),
        (b'M', b'M'),
        (b'R', b'Z'),
        (b'Z', b'N'),
        (b'M', b'M'),
        (b'R', b'N'),
    ] {
        (l, _) = l.step(op == b'R', op, pair.zoom, 1).unwrap();
        assert_eq!(l.state(), state);
    }
    assert_eq!(first, l);
}
#[test]
fn rejects_truncated_or_oversize_ipc() {
    for size in [0, 1, 1024 * 1024 + 1] {
        let (left, mut right) = UnixStream::pair().unwrap();
        right.write_all(b"i3-ipc").unwrap();
        right.write_all(&u32::to_ne_bytes(size)).unwrap();
        right.write_all(&4u32.to_ne_bytes()).unwrap();
        right.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(Ipc(left).tree().is_err());
    }
}

#[test]
fn focus_may_move_after_dispatch_without_losing_geometry_checks() {
    let mut tree = example();
    let p = Pair::bind(&tree, 100, 101, false).unwrap();
    let state = Layout {
        current: p.inspect(&tree, false).unwrap().unwrap(),
        original: None,
        hidden: false,
    };
    tree["floating_nodes"][0]["focused"] = json!(false);
    assert!(p.inspect(&tree, false).is_err());
    assert!(p.matches_layout(&tree, &state));
    for (field, value) in [("id", json!(55)), ("visible", json!(false))] {
        let mut invalid = tree.clone();
        invalid["floating_nodes"][0][field] = value;
        assert!(!p.matches_layout(&invalid, &state));
    }
    tree["floating_nodes"][0]["rect"]["x"] = json!(240);
    assert!(!p.matches_layout(&tree, &state));
}

#[test]
fn separate_workspace_leaf_may_take_focus_after_hide() {
    let src = example();
    let p = Pair::bind(&src, 100, 101, false).unwrap();
    let mut viewer = src["floating_nodes"][0].clone();
    viewer["focused"] = json!(false);
    viewer["visible"] = json!(false);
    let mut sibling = src.clone();
    sibling["floating_nodes"][0]["pid"] = json!(104);
    sibling["floating_nodes"][0]["id"] = json!(14);
    let mut tree = json!({"nodes":[sibling,{"type":"workspace","name":"__i3_scratch","floating_nodes":[viewer]}]});
    assert_eq!(p.observe(&tree, true).unwrap(), (None, false, false));
    tree["nodes"][0]["floating_nodes"][0]["focused"] = json!(false);
    tree["nodes"][0]["nodes"][0]["focused"] = json!(true);
    assert_eq!(p.observe(&tree, true).unwrap(), (None, false, true));
    tree["nodes"][1]["floating_nodes"][0]["id"] = json!(32);
    assert!(p.observe(&tree, true).is_err());
}
