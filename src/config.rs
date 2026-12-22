use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub interval_ms: u32,
    pub fahrenheit: bool,
    /// Flyout tint opacity (0..=255). Lower is more see-through.
    pub tint: u32,
    /// Font family for the widget and the flyout. Empty means the Windows system font.
    pub font: String,
    /// Taskbar widget text size in DIPs (9..=15).
    pub font_size: f32,
    /// Space between the widget's value columns in DIPs (2..=24). Label and block gaps scale with it.
    pub gap: f32,
    /// How rows are labelled in the taskbar widget: "icon", "text" or "both".
    pub label_style: String,
    /// Draw the taskbar row labels inside a colored badge so they stand apart from the values.
    pub label_badge: bool,
    /// Progress bars under the usage and VRAM rows of the flyout's CPU and GPU cards.
    pub cpu_gpu_bars: bool,
    /// Disks ("C:") hidden from the flyout. Everything connected is shown unless listed here.
    pub disks_hidden: Vec<String>,
    /// GPUs (by `GpuStats::key`) hidden from the flyout. Every GPU is shown unless listed here.
    pub gpus_hidden: Vec<String>,
    /// GPUs shown on the taskbar. Empty means "the first (discrete) GPU".
    pub gpus_pinned: Vec<String>,
    /// Disks pinned to the taskbar widget (each becomes a row).
    pub disks_pinned: Vec<String>,
    /// How disk space is shown: "used_total", "percent" or "free".
    pub disk_style: String,
    /// "combined": all disks in one Disks section; "split": every disk is its own section.
    pub disk_layout: String,
    /// Network speeds as "bytes" (KB/s, MB/s) or "bits" (Kbps, Mbps).
    pub net_unit: String,
    /// "combined": one Net row with download and upload; "split": download and upload are rows of their own.
    pub net_layout: String,
    /// Network adapters (by name) whose traffic is counted. Empty means all of them, as a total.
    pub net_adapters: Vec<String>,
    /// Displays whose taskbar shows the widget, by device name (`\.\DISPLAY2`). "*" means every display; empty means
    /// just the main one.
    pub widget_displays: Vec<String>,
    /// While a fullscreen app covers every display the widget is on, show it on another display instead.
    pub fullscreen_move: bool,
    /// The display it moves to (device name). Empty means whichever other display is free.
    pub fullscreen_display: String,
    /// How often Claude usage is read with `claude /usage`, in minutes (0 = never). Only runs while a Claude reading
    /// is switched on.
    pub claude_poll_minutes: u32,
    /// Set once the first-run welcome (settings page) has been shown.
    pub setup_shown: bool,
    /// Bumped when a release changes what saved settings mean, so one-time migrations run once.
    pub schema: u32,
    /// Metric ids pinned to the taskbar widget (kept in catalog order).
    pub pinned: Vec<String>,
    /// Order of the taskbar widget's rows ("cpu", "gpu", "ram", "disk", "net").
    pub row_order: Vec<String>,
    /// Order of the taskbar widget's columns (metric kinds, e.g. "usage", "temp").
    pub col_order: Vec<String>,
    /// Metric ids shown in the flyout cards (kept in catalog order).
    pub flyout: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
        Config {
            interval_ms: 1000,
            fahrenheit: false,
            tint: 150,
            font: String::new(),
            font_size: 12.0,
            gap: 8.0,
            label_style: "both".to_string(),
            label_badge: true,
            cpu_gpu_bars: false,
            disks_hidden: Vec::new(),
            gpus_hidden: Vec::new(),
            gpus_pinned: Vec::new(),
            disks_pinned: Vec::new(),
            disk_style: "used_total".to_string(),
            disk_layout: "combined".to_string(),
            net_unit: "bytes".to_string(),
            net_layout: "combined".to_string(),
            net_adapters: Vec::new(),
            widget_displays: Vec::new(),
            fullscreen_move: false,
            fullscreen_display: String::new(),
            claude_poll_minutes: 2,
            setup_shown: false,
            schema: 0,
            pinned: s(&["cpu.usage", "cpu.temp", "gpu.usage", "gpu.temp"]),
            row_order: crate::metrics::ROW_KEYS.iter().map(|k| k.to_string()).collect(),
            col_order: crate::metrics::COL_KEYS.iter().map(|k| k.to_string()).collect(),
            flyout: s(&[
                "cpu.usage",
                "cpu.clock",
                "cpu.temp",
                "cpu.power",
                "gpu.usage",
                "gpu.temp",
                "gpu.power",
                "gpu.core_clock",
                "gpu.mem_clock",
                "gpu.vram",
                "ram.usage",
                "ram.used",
            ]),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("TaskbarHWM").join("config.toml"))
}

/// Keeps only valid, unique keys (in their current order) and appends any that are missing.
fn fix_order(list: &mut Vec<String>, valid: &[&str]) {
    let mut seen: Vec<String> = Vec::new();
    list.retain(|k| {
        let ok = valid.contains(&k.as_str()) && !seen.contains(k);
        if ok {
            seen.push(k.clone());
        }
        ok
    });
    for v in valid {
        if !list.iter().any(|k| k == v) {
            list.push(v.to_string());
        }
    }
}

impl Config {
    /// Repairs hand-edited or older config files (unknown, duplicate or missing row/column keys).
    pub fn normalize(&mut self) {
        if !matches!(self.disk_layout.as_str(), "combined" | "split") {
            self.disk_layout = "combined".to_string();
        }
        if !matches!(self.disk_style.as_str(), "used_total" | "percent" | "free") {
            self.disk_style = "used_total".to_string();
        }
        if !matches!(self.claude_poll_minutes, 0 | 1 | 2 | 5 | 10) {
            self.claude_poll_minutes = 2;
        }
        if !matches!(self.net_layout.as_str(), "combined" | "split") {
            self.net_layout = "combined".to_string();
        }
        if !matches!(self.net_unit.as_str(), "bytes" | "bits") {
            self.net_unit = "bytes".to_string();
        }
        if !matches!(self.label_style.as_str(), "icon" | "text" | "both") {
            self.label_style = "both".to_string();
        }
        self.interval_ms = clamp_interval(self.interval_ms);
        self.tint = self.tint.min(255);
        self.font = self.font.trim().to_string();
        if self.font.chars().count() > 100 {
            self.font.clear();
        }
        self.font_size = if self.font_size.is_finite() { self.font_size.round().clamp(9.0, 15.0) } else { 12.0 };
        self.gap = if self.gap.is_finite() { self.gap.round().clamp(2.0, 24.0) } else { 8.0 };
        fix_order(&mut self.row_order, crate::metrics::ROW_KEYS);
        fix_order(&mut self.col_order, crate::metrics::COL_KEYS);
    }

    pub fn load() -> Config {
        let mut c = path().map(|p| read(&p)).unwrap_or_default();
        c.normalize();
        if c.schema < 1 {
            // RAM's "In use" row used to show "x / y GB"; it is now "Usage" (percent) plus a separate "Used".
            // Keep the amount visible in the flyout for people who had the old row on.
            if c.flyout.iter().any(|i| i == "ram.usage") && !c.flyout.iter().any(|i| i == "ram.used") {
                c.flyout.push("ram.used".to_string());
                c.flyout.sort_by_key(|i| crate::metrics::order(i));
            }
            c.schema = 1;
        }
        c
    }

    pub fn save(&self) {
        if KEEP_FILE.load(Ordering::Relaxed) {
            return;
        }
        if let Some(p) = path() {
            if let Ok(t) = toml::to_string_pretty(self) {
                let _ = write_whole(&p, &t);
            }
        }
    }
}

/// Set when the settings file exists but couldn't be read: saving would replace the user's settings with defaults.
static KEEP_FILE: AtomicBool = AtomicBool::new(false);

/// A settings file's text. Allows for the byte-order mark and the UTF-16 that some editors save.
fn decode(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        return String::from_utf16(&units).ok();
    }
    String::from_utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes).to_vec()).ok()
}

fn read(p: &Path) -> Config {
    // Something else (a virus scanner, a backup tool) can hold the file for a moment at sign-in: try a few times.
    let mut tries = 0;
    let bytes = loop {
        match std::fs::read(p) {
            Ok(b) => break b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Config::default(),
            Err(_) if tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(_) => {
                KEEP_FILE.store(true, Ordering::Relaxed);
                return Config::default();
            }
        }
    };
    decode(&bytes).and_then(|t| toml::from_str(&t).ok()).unwrap_or_else(|| {
        // A file that doesn't parse (a typo in a hand edit) would otherwise be overwritten with the defaults the next
        // time a setting changes. Keep it beside the original so nothing is lost.
        let _ = std::fs::write(p.with_extension("toml.bad"), &bytes);
        Config::default()
    })
}

/// Replaces the file in one step, so a crash or power cut mid-save leaves the old settings rather than half a file.
fn write_whole(p: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("toml.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, p)
}

// ---- Shared live config: the flyout edits it, the widget and sampler thread read it. ----

static CURRENT: OnceLock<Mutex<Config>> = OnceLock::new();
/// Sampling interval, readable from the sampler thread without locking.
pub static INTERVAL_MS: AtomicU32 = AtomicU32::new(1000);

fn clamp_interval(ms: u32) -> u32 {
    ms.clamp(250, 10_000)
}

/// Loads the config from disk and makes it the live config.
pub fn init() -> Config {
    let c = Config::load();
    INTERVAL_MS.store(clamp_interval(c.interval_ms), Ordering::Relaxed);
    let _ = CURRENT.set(Mutex::new(c.clone()));
    c
}

pub fn get() -> Config {
    CURRENT.get().and_then(|m| m.lock().ok().map(|c| c.clone())).unwrap_or_default()
}

/// Replaces the live config, applies the interval, and saves it to disk.
pub fn set(c: Config) {
    INTERVAL_MS.store(clamp_interval(c.interval_ms), Ordering::Relaxed);
    c.save();
    if let Some(m) = CURRENT.get() {
        if let Ok(mut g) = m.lock() {
            *g = c;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hwm-config-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("config.toml")
    }

    #[test]
    fn reads_files_saved_with_a_byte_order_mark_or_as_utf16() {
        let bom = scratch("bom");
        std::fs::write(&bom, "\u{feff}fahrenheit = true\n").unwrap();
        assert!(read(&bom).fahrenheit);

        let wide = scratch("utf16");
        let bytes: Vec<u8> = "\u{feff}fahrenheit = true\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::write(&wide, bytes).unwrap();
        assert!(read(&wide).fahrenheit);
    }

    #[test]
    fn a_file_that_does_not_parse_is_kept_aside() {
        let p = scratch("bad");
        std::fs::write(&p, "fahrenheit = tru").unwrap();
        assert!(!read(&p).fahrenheit);
        assert_eq!(std::fs::read_to_string(p.with_extension("toml.bad")).unwrap(), "fahrenheit = tru");
    }

    #[test]
    fn saving_replaces_the_file_and_leaves_nothing_behind() {
        let p = scratch("save");
        std::fs::write(&p, "old").unwrap();
        write_whole(&p, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "new");
        assert!(!p.with_extension("toml.tmp").exists());
    }
}
