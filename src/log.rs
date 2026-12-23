//! blox's log: what it did, for debugging.
//!
//! ```ignore
//! log_info!("board", "flash {} on {}", file, card);
//! log_debug!("addon", "ran {cmd}: {code}");
//! ```
//!
//! Each line: `2026-12-05 10:12:03.123 12345 DEBUG addon  ran …` (local time,
//! the pid: several blox can write to one file). They go to `$BLOX_LOG_FILE`,
//! else `logs/blox.log` in the blox sources this binary was built from (when
//! they are on this machine, ignored by git), else
//! `~/.local/state/blox/blox.log`. Past 4 MiB at start, the file becomes
//! `blox.log.1`.
//!
//! What is written: `$BLOX_LOG`, else `info`. A level (`error`, `warn`,
//! `info`, `debug`, `trace`, `off`), topics with their level
//! (`addon=trace,board=debug`) or both (`warn,tasks=debug`); a topic alone
//! means debug. `:dlog debug` / `:dlog addon=trace` change it while blox runs.
//!
//! The last lines of the session are also kept in memory: a report (`␣!`)
//! carries them. `:debuglog` (`:dlog`) opens the file.

use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Off = 0,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl Level {
    fn parse(s: &str) -> Option<Level> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "0" => Level::Off,
            "error" | "err" => Level::Error,
            "warn" | "warning" => Level::Warn,
            "info" => Level::Info,
            "debug" | "dbg" => Level::Debug,
            "trace" | "all" => Level::Trace,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Level::Off => "OFF",
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
            Level::Debug => "DEBUG",
            Level::Trace => "TRACE",
        }
    }
}

/// What is written: a level for every topic, some topics their own.
#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    pub level: Level,
    pub topics: HashMap<String, Level>,
}

impl Filter {
    /// `debug`, `addon=trace,board`, `warn,tasks=debug`... (None: not understood)
    pub fn parse(spec: &str) -> Option<Filter> {
        let mut f = Filter { level: Level::Info, topics: HashMap::new() };
        for part in spec.split([',', ' ']).map(str::trim).filter(|p| !p.is_empty()) {
            match part.split_once('=') {
                Some((t, l)) => {
                    f.topics.insert(t.trim().to_string(), Level::parse(l)?);
                }
                None => match Level::parse(part) {
                    Some(l) => f.level = l,
                    None if part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') => {
                        f.topics.insert(part.to_string(), Level::Debug);
                    }
                    None => return None,
                },
            }
        }
        Some(f)
    }

    pub fn allows(&self, level: Level, topic: &str) -> bool {
        level != Level::Off && level <= *self.topics.get(topic).unwrap_or(&self.level)
    }

    /// Back to the `BLOX_LOG` form.
    pub fn spec(&self) -> String {
        let mut parts = vec![self.level.name().to_ascii_lowercase()];
        let mut t: Vec<_> = self.topics.iter().collect();
        t.sort();
        parts.extend(t.into_iter().map(|(k, v)| format!("{k}={}", v.name().to_ascii_lowercase())));
        parts.join(",")
    }
}

const KEEP: usize = 400;
const ROTATE_AT: u64 = 4 << 20;

struct Logger {
    filter: Filter,
    /// opened at the first line (None after a failure: no retry each line)
    file: Option<Option<File>>,
    path: PathBuf,
    recent: VecDeque<String>,
    /// local time = UTC + this
    offset_s: i64,
    pid: u32,
}

static LOG: OnceLock<Mutex<Logger>> = OnceLock::new();

fn logger() -> &'static Mutex<Logger> {
    LOG.get_or_init(|| {
        let filter = std::env::var("BLOX_LOG").ok().and_then(|s| Filter::parse(&s)).unwrap_or(Filter { level: Level::Info, topics: HashMap::new() });
        Mutex::new(Logger { filter, file: None, path: log_path(), recent: VecDeque::new(), offset_s: utc_offset(), pid: std::process::id() })
    })
}

pub fn log_path() -> PathBuf {
    if let Some(p) = std::env::var_os("BLOX_LOG_FILE") {
        return PathBuf::from(p);
    }
    let src = PathBuf::from(env!("BLOX_SOURCE"));
    if src.join("Cargo.toml").is_file() {
        return src.join("logs/blox.log");
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".local/state/blox/blox.log")
}

/// The local time's offset from UTC, in seconds (`date +%z`; 0 without it).
fn utc_offset() -> i64 {
    if cfg!(test) {
        return 0;
    }
    let out = std::process::Command::new("date").arg("+%z").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    parse_offset(&out)
}

fn parse_offset(z: &str) -> i64 {
    let (sign, d) = match z.as_bytes().first() {
        Some(b'-') => (-1, &z[1..]),
        Some(b'+') => (1, &z[1..]),
        _ => return 0,
    };
    if d.len() != 4 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    let h: i64 = d[..2].parse().unwrap_or(0);
    let m: i64 = d[2..].parse().unwrap_or(0);
    sign * (h * 3600 + m * 60)
}

/// `YYYY-MM-DD hh:mm:ss.mmm` of a time in ms since 1970 (already local).
/// Today here, `2026-12-23`.
pub fn today() -> String {
    let offset = logger().lock().map(|l| l.offset_s).unwrap_or(0);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0) + offset * 1000;
    format_ms(ms).chars().take(10).collect()
}

fn format_ms(ms: i64) -> String {
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // civil from days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let (h, mi, s, milli) = (rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}.{milli:03}")
}

/// Would a line of this level and topic be written? (the macros ask first,
/// so a line that is not written is not formatted either)
pub fn enabled(level: Level, topic: &str) -> bool {
    logger().lock().map(|l| l.filter.allows(level, topic)).unwrap_or(false)
}

pub fn write(level: Level, topic: &str, msg: std::fmt::Arguments) {
    let Ok(mut l) = logger().lock() else { return };
    if !l.filter.allows(level, topic) {
        return;
    }
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0) + l.offset_s * 1000;
    let text = msg.to_string();
    let mut line = String::new();
    // continuation lines indented under the message
    for (i, part) in text.lines().enumerate() {
        if i == 0 {
            line = format!("{} {} {:<5} {:<8} {}", format_ms(ms), l.pid, level.name(), topic, part);
        } else {
            line.push_str("\n    ");
            line.push_str(part);
        }
    }
    if line.is_empty() {
        line = format!("{} {} {:<5} {:<8}", format_ms(ms), l.pid, level.name(), topic);
    }
    if l.recent.len() == KEEP {
        l.recent.pop_front();
    }
    l.recent.push_back(line.clone());
    if cfg!(test) && std::env::var_os("BLOX_LOG_FILE").is_none() {
        return;
    }
    if l.file.is_none() {
        let f = open(&l.path);
        l.file = Some(f);
    }
    if let Some(Some(f)) = l.file.as_mut() {
        // one write per line: lines of two blox don't mix
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
}

fn open(path: &PathBuf) -> Option<File> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if std::fs::metadata(path).map(|m| m.len() > ROTATE_AT).unwrap_or(false) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
    OpenOptions::new().create(true).append(true).open(path).ok()
}

/// The filter now.
pub fn filter() -> Filter {
    logger().lock().map(|l| l.filter.clone()).unwrap_or(Filter { level: Level::Info, topics: HashMap::new() })
}

pub fn set_filter(f: Filter) {
    if let Ok(mut l) = logger().lock() {
        l.filter = f;
    }
}

/// The last lines of this session (at most `n`), oldest first.
pub fn recent(n: usize) -> Vec<String> {
    logger().lock().map(|l| l.recent.iter().skip(l.recent.len().saturating_sub(n)).cloned().collect()).unwrap_or_default()
}

thread_local! {
    /// inside [`guarded`]: whose panic would be caught
    static GUARDED: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// `f` of a library that may panic on odd input: None then, a line in the
/// log, and blox goes on.
pub fn guarded<X>(what: &'static str, f: impl FnOnce() -> X) -> Option<X> {
    let before = GUARDED.replace(Some(what));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    GUARDED.set(before);
    r.ok()
}

/// A panic goes into the log. In the main thread it ends blox: the terminal
/// is given back and the message shown. One in a background thread leaves the
/// screen alone, blox is still running in it: who waits for that thread sees
/// that it is gone and says so.
pub fn install_panic_hook(give_back: fn()) {
    std::panic::set_hook(Box::new(move |info| {
        if let Some(what) = GUARDED.get() {
            write(Level::Warn, "panic", format_args!("{what}: {info}"));
            return;
        }
        let bt = std::backtrace::Backtrace::force_capture();
        write(Level::Error, "panic", format_args!("{info}\n{bt}"));
        if std::thread::current().name() == Some("main") {
            give_back();
            eprintln!("blox: {info}\nblox: where it was is in {}", log_path().display());
        }
    }));
}

#[macro_export]
macro_rules! log_at {
    ($lvl:expr, $topic:expr, $($arg:tt)+) => {
        if $crate::log::enabled($lvl, $topic) {
            $crate::log::write($lvl, $topic, format_args!($($arg)+));
        }
    };
}
#[macro_export]
macro_rules! log_error { ($topic:expr, $($arg:tt)+) => { $crate::log_at!($crate::log::Level::Error, $topic, $($arg)+) }; }
#[macro_export]
macro_rules! log_warn { ($topic:expr, $($arg:tt)+) => { $crate::log_at!($crate::log::Level::Warn, $topic, $($arg)+) }; }
#[macro_export]
macro_rules! log_info { ($topic:expr, $($arg:tt)+) => { $crate::log_at!($crate::log::Level::Info, $topic, $($arg)+) }; }
#[macro_export]
macro_rules! log_debug { ($topic:expr, $($arg:tt)+) => { $crate::log_at!($crate::log::Level::Debug, $topic, $($arg)+) }; }
#[macro_export]
macro_rules! log_trace { ($topic:expr, $($arg:tt)+) => { $crate::log_at!($crate::log::Level::Trace, $topic, $($arg)+) }; }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters() {
        let f = Filter::parse("warn,addon=trace,board").unwrap();
        assert!(f.allows(Level::Warn, "x") && !f.allows(Level::Info, "x"));
        assert!(f.allows(Level::Trace, "addon"));
        assert!(f.allows(Level::Debug, "board") && !f.allows(Level::Trace, "board"));
        assert_eq!(Filter::parse(&f.spec()), Some(f));
        assert!(Filter::parse("addon=loud").is_none());
        assert!(!Filter::parse("off").unwrap().allows(Level::Error, "x"));
    }

    #[test]
    fn times() {
        assert_eq!(format_ms(0), "1970-01-01 00:00:00.000");
        // 2026-12-05 10:12:03.123
        assert_eq!(format_ms(1_796_465_523_123), "2026-12-05 10:12:03.123");
        assert_eq!(format_ms(951_782_400_000), "2000-02-29 00:00:00.000");
        assert_eq!(parse_offset("+0100"), 3600);
        assert_eq!(parse_offset("-0530"), -(5 * 3600 + 30 * 60));
        assert_eq!(parse_offset("junk"), 0);
    }
}
