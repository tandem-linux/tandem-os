//! On-demand ACI provider for Bluetooth adapter power, device discovery, and connection control.
use aci_sdk::{Invocation, Manifest, Provider, public_error};
use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use std::process::Command;

fn manifest() -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_value(json!({
        "id": "org.tandem.Bluetooth",
        "name": "蓝牙设备",
        "description": "Manage Bluetooth power and device connections.",
        "entities": [
            {
                "id": "PowerState",
                "schema": {
                    "type": "object",
                    "properties": {
                        "powered": {"type": "boolean", "title": "蓝牙已开启"}
                    },
                    "required": ["powered"],
                    "additionalProperties": false
                }
            },
            {
                "id": "BluetoothDevice",
                "schema": {
                    "type": "object",
                    "properties": {
                        "address": {"type": "string", "title": "MAC 地址"},
                        "name": {"type": "string", "title": "设备名称"},
                        "paired": {"type": "boolean", "title": "已配对"},
                        "connected": {"type": "boolean", "title": "已连接"},
                        "trusted": {"type": "boolean", "title": "已信任"},
                        "icon": {"type": "string", "title": "设备类型"}
                    },
                    "required": ["address", "name", "paired", "connected", "trusted", "icon"],
                    "additionalProperties": false
                }
            },
            {
                "id": "DeviceList",
                "schema": {
                    "type": "object",
                    "properties": {
                        "count": {"type": "integer", "title": "设备数量", "minimum": 0},
                        "devices": {
                            "type": "array",
                            "items": {"$ref": "BluetoothDevice"}
                        }
                    },
                    "required": ["count", "devices"],
                    "additionalProperties": false
                }
            },
            {
                "id": "ConnectionResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "address": {"type": "string", "title": "MAC 地址"},
                        "name": {"type": "string", "title": "设备名称"},
                        "connected": {"type": "boolean", "title": "是否已连接"}
                    },
                    "required": ["address", "name", "connected"],
                    "additionalProperties": false
                }
            }
        ],
        "actions": [
            {
                "id": "get_power",
                "name": "获取蓝牙开关状态",
                "description": "查询当前默认蓝牙适配器是否已开启。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "PowerState"}
            },
            {
                "id": "set_power",
                "name": "设置蓝牙开关",
                "description": "开启或关闭系统默认蓝牙适配器，并返回更新后的开关状态。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "enabled": {"type": "boolean", "title": "开关", "default": true}
                    },
                    "required": ["enabled"],
                    "additionalProperties": false
                },
                "output": {"$ref": "PowerState"}
            },
            {
                "id": "list_devices",
                "name": "获取蓝牙设备列表",
                "description": "列出系统已知的蓝牙设备及其配对、信任与连接状态。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "DeviceList"}
            },
            {
                "id": "connect_device",
                "name": "连接蓝牙设备",
                "description": "按蓝牙 MAC 地址（如 AA:BB:CC:DD:EE:FF）连接指定蓝牙设备。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "address": {"type": "string", "title": "蓝牙 MAC 地址"}
                    },
                    "required": ["address"],
                    "additionalProperties": false
                },
                "output": {"$ref": "ConnectionResult"}
            },
            {
                "id": "disconnect_device",
                "name": "断开蓝牙设备",
                "description": "按蓝牙 MAC 地址断开指定蓝牙设备的连接。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "address": {"type": "string", "title": "蓝牙 MAC 地址"}
                    },
                    "required": ["address"],
                    "additionalProperties": false
                },
                "output": {"$ref": "ConnectionResult"}
            },
            {
                "id": "list_connected",
                "name": "获取已连接蓝牙列表",
                "description": "仅列出当前处于已连接状态的蓝牙设备。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "DeviceList"}
            }
        ]
    }))?;
    manifest.validate()?;
    Ok(manifest)
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn normalize_mac(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let octets: Vec<&str> = trimmed.split(':').collect();
    ensure!(
        octets.len() == 6
            && octets
                .iter()
                .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit())),
        public_error("Invalid Bluetooth MAC address. Use the format AA:BB:CC:DD:EE:FF.")
    );
    Ok(trimmed.to_ascii_uppercase())
}

fn run_bluetoothctl(args: &[&str]) -> Result<String> {
    let output = Command::new("bluetoothctl")
        .args(args)
        .output()
        .map_err(|_| public_error("Could not run bluetoothctl. Check that BlueZ is installed."))?;
    ensure!(
        output.status.success(),
        public_error(
            "bluetoothctl failed. Check that the Bluetooth service is running and the adapter is available."
        )
    );
    Ok(strip_ansi(&String::from_utf8_lossy(&output.stdout)))
}

fn parse_controller_powered(raw: &str) -> Result<bool> {
    for line in strip_ansi(raw).lines() {
        if let Some((key, value)) = line.trim().split_once(':')
            && key.trim() == "Powered"
        {
            return Ok(value.trim().eq_ignore_ascii_case("yes"));
        }
    }
    Err(public_error(
        "Could not read the Bluetooth power state. Check that an adapter is available.",
    ))
}

fn get_power() -> Result<Value> {
    let powered = parse_controller_powered(&run_bluetoothctl(&["show"])?)?;
    Ok(json!({ "powered": powered }))
}

fn set_power(enabled: bool) -> Result<Value> {
    run_bluetoothctl(&["power", if enabled { "on" } else { "off" }])?;
    let state = get_power()?;
    ensure!(
        state["powered"].as_bool() == Some(enabled),
        public_error(
            "Bluetooth power did not reach the requested state. Check get_power before retrying."
        )
    );
    Ok(state)
}

fn parse_devices_list(raw: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    for line in strip_ansi(raw).lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("Device ") else {
            continue;
        };
        let mut parts = rest.splitn(2, char::is_whitespace);
        let Some(mac_raw) = parts.next() else {
            continue;
        };
        let Ok(address) = normalize_mac(mac_raw) else {
            continue;
        };
        let name = parts.next().unwrap_or("").trim().to_owned();
        result.push((address, name));
    }
    result
}

fn parse_device_info(address: &str, fallback_name: &str, raw: &str) -> Result<Value> {
    let mut name = String::new();
    let mut alias = String::new();
    let mut icon = String::new();
    let mut paired = false;
    let mut connected = None;
    let mut trusted = false;

    for line in strip_ansi(raw).lines() {
        let trimmed = line.trim();
        if let Some((key, value)) = trimmed.split_once(':') {
            let value = value.trim();
            match key.trim() {
                "Name" => name = value.to_owned(),
                "Alias" => alias = value.to_owned(),
                "Icon" => icon = value.to_owned(),
                "Paired" => paired = value.eq_ignore_ascii_case("yes"),
                "Connected" if value.eq_ignore_ascii_case("yes") => connected = Some(true),
                "Connected" if value.eq_ignore_ascii_case("no") => connected = Some(false),
                "Trusted" => trusted = value.eq_ignore_ascii_case("yes"),
                _ => {}
            }
        }
    }

    let final_name = if !alias.is_empty() {
        alias
    } else if !name.is_empty() {
        name
    } else {
        fallback_name.to_owned()
    };

    let connected = connected.ok_or_else(|| {
        public_error(
            "Could not verify the Bluetooth connection. Check list_connected before retrying.",
        )
    })?;
    Ok(json!({
        "address": address,
        "name": final_name,
        "paired": paired,
        "connected": connected,
        "trusted": trusted,
        "icon": icon
    }))
}

fn inspect_device(address: &str, fallback_name: &str) -> Result<Value> {
    let raw = run_bluetoothctl(&["info", address])?;
    parse_device_info(address, fallback_name, &raw)
}

fn collect_devices(only_connected: bool) -> Result<Value> {
    let entries = if only_connected {
        match run_bluetoothctl(&["devices", "Connected"]) {
            Ok(raw) => parse_devices_list(&raw),
            Err(_) => parse_devices_list(&run_bluetoothctl(&["devices"])?),
        }
    } else {
        parse_devices_list(&run_bluetoothctl(&["devices"])?)
    };

    let mut devices = Vec::new();
    for (address, name) in entries {
        // Listings can fall back to the device name, but writes must verify the actual state.
        let info = inspect_device(&address, &name).unwrap_or_else(|_| {
            json!({
                "address": address,
                "name": name,
                "paired": false,
                "connected": false,
                "trusted": false,
                "icon": ""
            })
        });
        if only_connected && info["connected"] != true {
            continue;
        }
        devices.push(info);
    }

    Ok(json!({
        "count": devices.len(),
        "devices": devices
    }))
}

fn connect_device(raw_address: &str, connect: bool) -> Result<Value> {
    let address = normalize_mac(raw_address)?;
    let verb = if connect { "connect" } else { "disconnect" };
    run_bluetoothctl(&[verb, &address])?;
    let info = inspect_device(&address, &address)?;
    ensure!(
        info["connected"] == connect,
        public_error(if connect {
            "The Bluetooth device is disconnected. Check that it is turned on and in range."
        } else {
            "The Bluetooth device is still connected. Check list_connected before retrying."
        })
    );
    Ok(json!({
        "address": address,
        "name": info["name"],
        "connected": connect
    }))
}

fn handle(call: Invocation) -> Result<Value> {
    match call.action.as_str() {
        "get_power" => get_power(),
        "set_power" => {
            let enabled = call.args["enabled"]
                .as_bool()
                .context("Expected a boolean for 'enabled'.")?;
            set_power(enabled)
        }
        "list_devices" => collect_devices(false),
        "list_connected" => collect_devices(true),
        "connect_device" => {
            let address = call.args["address"]
                .as_str()
                .context("Expected a Bluetooth address.")?;
            connect_device(address, true)
        }
        "disconnect_device" => {
            let address = call.args["address"]
                .as_str()
                .context("Expected a Bluetooth address.")?;
            connect_device(address, false)
        }
        other => bail!("Unsupported action: {other}"),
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
    fn manifest_is_valid() {
        assert!(manifest().is_ok());
    }

    #[test]
    fn parses_controller_power_state() {
        let on = "Controller AA:BB:CC:DD:EE:FF (public)\n\tPowered: yes\n\tDiscoverable: no\n";
        let off = "Controller AA:BB:CC:DD:EE:FF (public)\n\tPowered: no\n";
        assert!(parse_controller_powered(on).unwrap());
        assert!(!parse_controller_powered(off).unwrap());
        assert!(parse_controller_powered("No default controller available").is_err());
    }

    #[test]
    fn validates_and_normalizes_mac_addresses() {
        assert_eq!(
            normalize_mac("02:00:00:00:00:a1").unwrap(),
            "02:00:00:00:00:A1"
        );
        let error = normalize_mac("--version").unwrap_err();
        assert_eq!(
            aci_sdk::public_detail(&error),
            Some(&json!(
                "Invalid Bluetooth MAC address. Use the format AA:BB:CC:DD:EE:FF."
            ))
        );
        assert!(normalize_mac("AA:BB:CC").is_err());
        assert!(normalize_mac("GG:BB:CC:DD:EE:FF").is_err());
    }

    #[test]
    fn parses_bluetoothctl_devices_and_info() {
        let list_raw = "\
\x1b[0;94mDevice 02:00:00:00:00:01 Headphones Pro\x1b[0m
Device 02:00:00:00:00:02 Demo Phone
";
        let devices = parse_devices_list(list_raw);
        assert_eq!(
            devices,
            vec![
                ("02:00:00:00:00:01".into(), "Headphones Pro".into()),
                ("02:00:00:00:00:02".into(), "Demo Phone".into())
            ]
        );

        let info_raw = "\
Device 02:00:00:00:00:01 (public)
\tName: Headphones
\tAlias: Headphones Pro
\tIcon: audio-headset
\tPaired: yes
\tTrusted: yes
\tConnected: yes
";
        let parsed = parse_device_info("02:00:00:00:00:01", "fallback", info_raw).unwrap();
        assert_eq!(
            parsed,
            json!({
                "address": "02:00:00:00:00:01",
                "name": "Headphones Pro",
                "paired": true,
                "connected": true,
                "trusted": true,
                "icon": "audio-headset"
            })
        );
    }

    #[test]
    fn missing_connection_state_is_not_a_verified_disconnect() {
        for raw in ["Device not available", "Connected: unknown"] {
            let error = parse_device_info("AA:BB:CC:DD:EE:FF", "fallback", raw).unwrap_err();
            assert!(aci_sdk::public_detail(&error).is_some());
        }
        let info = parse_device_info("AA:BB:CC:DD:EE:FF", "fallback", "Connected: no").unwrap();
        assert_eq!(info["connected"], false);
    }
}
