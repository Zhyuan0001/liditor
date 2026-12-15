//! Optional diagnostics (`LIDITOR_DIAG=1` or `--diag`): appends startup facts, slow poll phases
//! and frame timings to `diag.log` in the state directory (or `LIDITOR_DIAG_FILE`). Off by
//! default and free (one atomic load) when disabled.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

static ENABLED: AtomicBool = AtomicBool::new(false);
static LOG: OnceLock<Mutex<std::fs::File>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();
static MAX_FRAME_BITS: AtomicU64 = AtomicU64::new(0);

/// Enable diagnostics when `force_arg` (`--diag`) or `LIDITOR_DIAG=1` is set.
pub(crate) fn init(force_arg: bool) {
    let env_on = std::env::var("LIDITOR_DIAG")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
        .unwrap_or(false);
    if !(force_arg || env_on) {
        return;
    }
    let path = std::env::var("LIDITOR_DIAG_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let state = liditor_core::config::state_file();
            state.parent().map(|p| p.join("diag.log")).unwrap_or_else(|| PathBuf::from("diag.log"))
        });
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = LOG.set(Mutex::new(file));
    }
    START.get_or_init(Instant::now);
    ENABLED.store(LOG.get().is_some(), Ordering::Relaxed);
    log(format!(
        "=== Liditor {} diag session: os={} arch={} diag={} ===",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        path.display()
    ));
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub(crate) fn log(msg: impl AsRef<str>) {
    if !enabled() {
        return;
    }
    if let Some(lock) = LOG.get() {
        if let Ok(mut file) = lock.lock() {
            let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
            let _ = writeln!(file, "[{t:8.3}s] {}", msg.as_ref());
            let _ = file.flush();
        }
    }
}

/// Record a frame interval (wall time between polls) and log slow frames / a moving maximum.
pub(crate) fn frame(ms: f32) {
    if !enabled() {
        return;
    }
    let bits = ms.max(0.0).to_bits() as u64;
    let prev = MAX_FRAME_BITS.fetch_max(bits, Ordering::Relaxed);
    let prev_ms = f32::from_bits(prev as u32);
    if ms > 60.0 && (ms > prev_ms * 1.05 || ms >= 500.0) {
        log(format!("frame {ms:.1} ms (max {:.1} ms)", ms.max(prev_ms)));
    }
}
