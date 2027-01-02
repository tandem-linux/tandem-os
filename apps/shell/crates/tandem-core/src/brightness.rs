//! Real Linux backlight state via sysfs and explicit brightnessctl writes.
//! Extracted from WacOS `brightness.rs`.

use crate::system_status::command_with_timeout;
use std::{
    env, fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

const ROOT: &str = "/sys/class/backlight";
const MAX_DEVICES: usize = 32;

#[derive(Clone, Debug)]
pub struct BacklightDevice {
    pub id: String,
    pub kind: String,
    pub current: u64,
    pub maximum: u64,
    pub value: f32,
    pub actual: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BrightnessStatus {
    pub value: Option<f32>,
    pub device: Option<String>,
    pub devices: Vec<BacklightDevice>,
    pub write_tool_available: bool,
    pub unavailable: Vec<String>,
}

impl BrightnessStatus {
    pub fn read() -> Self {
        Self::read_device(None)
    }

    pub fn read_device(selected: Option<&str>) -> Self {
        let mut status = read_from(Path::new(ROOT), selected);
        status.write_tool_available = executable_available("brightnessctl");
        if !status.write_tool_available {
            status
                .unavailable
                .push("brightnessctl is unavailable; hardware brightness is read-only".into());
        }
        status
    }

    pub fn request() -> Receiver<Self> {
        Self::request_device(None)
    }

    pub fn request_device(selected: Option<String>) -> Receiver<Self> {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(Self::read_device(selected.as_deref()));
        });
        receiver
    }
}

fn read_from(root: &Path, selected: Option<&str>) -> BrightnessStatus {
    let mut status = BrightnessStatus::default();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) => {
            status
                .unavailable
                .push(format!("Backlight devices unavailable: {error}"));
            return status;
        }
    };
    let mut names = Vec::new();
    for entry in entries.take(MAX_DEVICES + 1) {
        if let Ok(entry) = entry
            && let Ok(id) = entry.file_name().into_string()
            && valid_device(&id)
        {
            names.push(id);
        }
    }
    names.sort();
    names.truncate(MAX_DEVICES);
    for id in names {
        match read_one(root, &id) {
            Ok(device) => status.devices.push(device),
            Err(error) => status.unavailable.push(error),
        }
    }
    let chosen = match selected {
        Some(id) => status.devices.iter().find(|device| device.id == id),
        None if status.devices.len() == 1 => status.devices.first(),
        None => None,
    };
    if let Some(device) = chosen {
        status.value = Some(device.value);
        status.device = Some(device.id.clone());
    }
    status
}

fn read_one(root: &Path, id: &str) -> Result<BacklightDevice, String> {
    if !valid_device(id) {
        return Err("Invalid backlight device name".into());
    }
    let directory = root.join(id);
    let maximum = number(&directory.join("max_brightness"))?;
    if maximum == 0 {
        return Err(format!("Backlight {id} reports zero maximum"));
    }
    let actual_path = directory.join("actual_brightness");
    let (current, actual) = match fs::metadata(&actual_path) {
        Ok(_) => (number(&actual_path)?, true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            (number(&directory.join("brightness"))?, false)
        }
        Err(error) => return Err(format!("Backlight {id}: {error}")),
    };
    if current > maximum {
        return Err(format!("Backlight {id} exceeds maximum"));
    }
    let kind = text(&directory.join("type")).unwrap_or_default();
    Ok(BacklightDevice {
        id: id.into(),
        kind,
        current,
        maximum,
        value: current as f32 / maximum as f32,
        actual,
    })
}

fn text(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(129)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    String::from_utf8(bytes)
        .map(|value| value.trim().into())
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn number(path: &Path) -> Result<u64, String> {
    text(path)?
        .parse()
        .map_err(|_| format!("{}: invalid numeric brightness", path.display()))
}

fn valid_device(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && !id.starts_with(['.', '-'])
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-.:".contains(&byte))
}

fn executable_available(program: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|directory| {
            fs::metadata(directory.join(program)).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        })
    })
}

fn target_value(value: f32, maximum: u64) -> Result<u64, String> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) || maximum == 0 {
        return Err("Brightness must be finite and in [0, 1]".into());
    }
    Ok((f64::from(value) * maximum as f64)
        .round()
        .min(maximum as f64) as u64)
}

pub fn set_brightness(device: &str, value: f32) -> Result<(), String> {
    if !valid_device(device) {
        return Err("Invalid backlight device name".into());
    }
    let actual_device = read_one(Path::new(ROOT), device)?;
    let raw = target_value(value, actual_device.maximum)?.to_string();
    command_with_timeout(
        "brightnessctl",
        &["--class", "backlight", "--device", device, "set", &raw],
        Duration::from_millis(1200),
    )
    .map(|_| ())
    .map_err(|error| error.to_string())
}

pub fn request_action(device: String, value: f32) -> Receiver<Result<(), String>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(set_brightness(&device, value));
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_single_backlight_device() {
        let dir = tempfile::tempdir().unwrap();
        let dev = dir.path().join("intel_backlight");
        fs::create_dir(&dev).unwrap();
        fs::write(dev.join("actual_brightness"), "300\n").unwrap();
        fs::write(dev.join("brightness"), "500\n").unwrap();
        fs::write(dev.join("max_brightness"), "1000\n").unwrap();
        fs::write(dev.join("type"), "raw\n").unwrap();

        let status = read_from(dir.path(), None);
        assert_eq!(status.value, Some(0.3));
        assert_eq!(status.device.as_deref(), Some("intel_backlight"));
    }
}
