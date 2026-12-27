//! Sanitized structured JSONL logging with daily rotation and 14-day retention.
use anyhow::{Context, Result, ensure};
use jiff::{ToSpan, Zoned, civil::Date};
use serde_json::{Map, Number, Value};
use std::{
    env,
    fmt::Debug,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use tracing::{
    Event, Id, Level, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Record},
};

pub const RETENTION_DAYS: i64 = 14;
const FILE_PREFIX: &str = "aci-manager-";
const FILE_SUFFIX: &str = ".jsonl";

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static LAST_CLEANUP: Mutex<Option<Date>> = Mutex::new(None);

pub fn init() {
    let max_level = parse_level_from_env();
    let dir = resolve_log_dir().ok();
    let mut removed = 0usize;
    let sink = dir.as_ref().and_then(|path| {
        let today = Zoned::now().date();
        let mut sink = DailySink::open(path.clone(), today, RETENTION_DAYS).ok()?;
        removed = sink.take_initial_cleanup();
        let _ = LOG_DIR.set(path.clone());
        if let Ok(mut guard) = LAST_CLEANUP.lock() {
            *guard = Some(today);
        }
        Some(sink)
    });
    let subscriber = JsonLogSubscriber {
        max_level,
        sink: Mutex::new(sink),
    };
    let _ = tracing::subscriber::set_global_default(subscriber);
    if removed > 0 {
        tracing::info!(
            event = "log.cleanup",
            removed_files = removed,
            retention_days = RETENTION_DAYS
        );
    }
}

/// Trigger expired-log cleanup across midnight even when the daemon is idle.
pub fn cleanup_if_needed() {
    let Some(dir) = LOG_DIR.get() else {
        return;
    };
    let today = Zoned::now().date();
    {
        let Ok(mut guard) = LAST_CLEANUP.lock() else {
            return;
        };
        if *guard == Some(today) {
            return;
        }
        *guard = Some(today);
    }
    let removed = cleanup_expired_in(dir, today, RETENTION_DAYS);
    if removed > 0 {
        tracing::info!(
            event = "log.cleanup",
            removed_files = removed,
            retention_days = RETENTION_DAYS
        );
    }
}

fn resolve_log_dir() -> Result<PathBuf> {
    let base = env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("HOME").unwrap_or_default())
                .join(".local")
                .join("state")
        });
    let dir = base.join("aci").join("logs");
    ensure!(dir.is_absolute(), "InvalidLogPath");
    prepare_private_dir(&dir)?;
    Ok(dir)
}

fn prepare_private_dir(dir: &Path) -> Result<()> {
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Err(err) = fs::DirBuilder::new().mode(0o700).create(dir)
        && err.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(err.into());
    }
    let meta = fs::symlink_metadata(dir)?;
    ensure!(meta.is_dir(), "UnexpectedLogDirectory");
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn parse_level_from_env() -> Level {
    let raw = env::var("ACI_LOG")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| env::var("RUST_LOG").ok());
    raw.as_deref()
        .and_then(parse_level_filter)
        .unwrap_or(Level::INFO)
}

fn parse_level_filter(spec: &str) -> Option<Level> {
    let mut fallback = None;
    for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((target, level)) = part.split_once('=') {
            if target.trim() == "aci_manager" {
                return parse_level(level.trim());
            }
        } else if let Some(level) = parse_level(part) {
            fallback = Some(level);
        }
    }
    fallback
}

fn parse_level(raw: &str) -> Option<Level> {
    match raw.to_ascii_lowercase().as_str() {
        "error" => Some(Level::ERROR),
        "warn" | "warning" => Some(Level::WARN),
        "info" => Some(Level::INFO),
        "debug" => Some(Level::DEBUG),
        "trace" => Some(Level::TRACE),
        _ => None,
    }
}

fn log_file_name(date: Date) -> String {
    format!("{FILE_PREFIX}{date}{FILE_SUFFIX}")
}

fn parse_log_date(name: &str) -> Option<Date> {
    let date_part = name.strip_prefix(FILE_PREFIX)?.strip_suffix(FILE_SUFFIX)?;
    if date_part.len() != 10 {
        return None;
    }
    date_part.parse::<Date>().ok()
}

pub fn cleanup_expired_in(dir: &Path, today: Date, retention_days: i64) -> usize {
    if retention_days <= 0 {
        return 0;
    }
    let Ok(cutoff) = today.checked_sub(retention_days.days()) else {
        return 0;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(date) = parse_log_date(name) else {
            continue;
        };
        if date <= cutoff
            && fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_file())
            && fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

struct DailySink {
    dir: PathBuf,
    retention_days: i64,
    current_date: Date,
    file: File,
    initial_cleanup: usize,
}

impl DailySink {
    fn open(dir: PathBuf, today: Date, retention_days: i64) -> Result<Self> {
        prepare_private_dir(&dir)?;
        let initial_cleanup = cleanup_expired_in(&dir, today, retention_days);
        let file = open_log_file(&dir.join(log_file_name(today)))?;
        Ok(Self {
            dir,
            retention_days,
            current_date: today,
            file,
            initial_cleanup,
        })
    }

    fn take_initial_cleanup(&mut self) -> usize {
        std::mem::take(&mut self.initial_cleanup)
    }

    /// Returns count of expired files removed when a date rollover occurred.
    fn write_line(&mut self, date: Date, line: &[u8]) -> Result<usize> {
        let mut removed = 0;
        if date != self.current_date {
            removed = cleanup_expired_in(&self.dir, date, self.retention_days);
            self.file = open_log_file(&self.dir.join(log_file_name(date)))?;
            self.current_date = date;
        }
        self.file.write_all(line)?;
        Ok(removed)
    }
}

fn open_log_file(path: &Path) -> Result<File> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        ensure!(meta.file_type().is_file(), "UnexpectedLogFile");
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot open log file {}", path.display()))
}

struct JsonLogSubscriber {
    max_level: Level,
    sink: Mutex<Option<DailySink>>,
}

impl Subscriber for JsonLogSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target().starts_with("aci_manager") && *metadata.level() <= self.max_level
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        if !self.enabled(event.metadata()) {
            return;
        }
        let now = Zoned::now();
        let mut fields = Map::new();
        fields.insert(
            "ts".into(),
            Value::String(now.strftime("%Y-%m-%dT%H:%M:%S%.3f%:z").to_string()),
        );
        fields.insert(
            "level".into(),
            Value::String(event.metadata().level().as_str().into()),
        );
        fields.insert(
            "target".into(),
            Value::String(event.metadata().target().into()),
        );
        let mut visitor = JsonVisitor(&mut fields);
        event.record(&mut visitor);

        let Ok(mut line) = serde_json::to_vec(&Value::Object(fields)) else {
            return;
        };
        line.push(b'\n');

        let mut removed = 0;
        if let Ok(mut guard) = self.sink.lock()
            && let Some(sink) = guard.as_mut()
            && let Ok(count) = sink.write_line(now.date(), &line)
        {
            removed = count;
        }
        let _ = io::stderr().write_all(&line);
        if removed > 0 {
            if let Ok(mut guard) = LAST_CLEANUP.lock() {
                *guard = Some(now.date());
            }
            tracing::info!(
                event = "log.cleanup",
                removed_files = removed,
                retention_days = RETENTION_DAYS
            );
        }
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

struct JsonVisitor<'a>(&'a mut Map<String, Value>);

impl Visit for JsonVisitor<'_> {
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.insert(field.name().into(), Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.insert(field.name().into(), Value::from(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        if let Some(number) = Number::from_f64(value) {
            self.0.insert(field.name().into(), Value::Number(number));
        }
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.insert(field.name().into(), Value::Bool(value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0
            .insert(field.name().into(), Value::String(value.into()));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.0
            .insert(field.name().into(), Value::String(value.to_string()));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0
            .insert(field.name().into(), Value::String(format!("{value:?}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn cleanup_removes_only_expired_manager_logs_beyond_14_days() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("logs");
        prepare_private_dir(&dir)?;
        let today = Date::constant(2026, 12, 22);

        let keep_today = dir.join("aci-manager-2026-12-22.jsonl");
        let keep_13d = dir.join("aci-manager-2026-12-09.jsonl");
        let drop_14d = dir.join("aci-manager-2026-12-08.jsonl");
        let drop_old = dir.join("aci-manager-2026-11-01.jsonl");
        let unrelated = dir.join("notes.txt");
        let target = dir.join("keep-target.txt");
        let link = dir.join("aci-manager-2025-01-01.jsonl");
        for path in [
            &keep_today,
            &keep_13d,
            &drop_14d,
            &drop_old,
            &unrelated,
            &target,
        ] {
            fs::write(path, b"{}\n")?;
        }
        symlink(&target, &link)?;

        let removed = cleanup_expired_in(&dir, today, RETENTION_DAYS);
        assert_eq!(removed, 2);
        assert!(keep_today.exists());
        assert!(keep_13d.exists());
        assert!(!drop_14d.exists());
        assert!(!drop_old.exists());
        assert!(unrelated.exists());
        assert!(target.exists());
        assert!(link.symlink_metadata().is_ok());
        Ok(())
    }

    #[test]
    fn daily_sink_uses_private_permissions_rotates_and_expires_old_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("aci").join("logs");
        let day1 = Date::constant(2026, 12, 1);
        let day16 = Date::constant(2026, 12, 16);

        let mut sink = DailySink::open(dir.clone(), day1, RETENTION_DAYS)?;
        assert_eq!(fs::metadata(&dir)?.permissions().mode() & 0o777, 0o700);
        assert_eq!(sink.write_line(day1, b"{\"event\":\"one\"}\n")?, 0);
        let file1 = dir.join("aci-manager-2026-12-01.jsonl");
        assert_eq!(fs::metadata(&file1)?.permissions().mode() & 0o777, 0o600);

        let removed = sink.write_line(day16, b"{\"event\":\"two\"}\n")?;
        assert_eq!(removed, 1);
        assert!(!file1.exists());
        let file16 = dir.join("aci-manager-2026-12-16.jsonl");
        assert_eq!(fs::metadata(&file16)?.permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_to_string(&file16)?, "{\"event\":\"two\"}\n");
        Ok(())
    }

    #[test]
    fn level_filter_parses_plain_and_module_directives() {
        assert_eq!(parse_level_filter("debug"), Some(Level::DEBUG));
        assert_eq!(parse_level_filter("WARN"), Some(Level::WARN));
        assert_eq!(
            parse_level_filter("error,aci_manager=debug,zbus=trace"),
            Some(Level::DEBUG)
        );
        assert_eq!(parse_level_filter("zbus=debug"), None);
    }
}
