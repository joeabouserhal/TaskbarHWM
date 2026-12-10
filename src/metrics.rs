//! Catalog of every metric the user can show, and how to format it from a Snapshot.
use crate::ranges::Ranges;
use crate::config::Config;
use crate::sensors::disk::DiskStats;
use crate::sensors::gpu::GpuStats;
use crate::sensors::Snapshot;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Cpu,
    Gpu,
    Ram,
    Disk,
    Net,
    Claude,
}

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Section::Cpu => "CPU",
            Section::Gpu => "GPU",
            Section::Ram => "RAM",
            Section::Disk => "Disks",
            Section::Net => "Net",
            Section::Claude => "Claude",
        }
    }

    /// Stable id used in the config's row order.
    pub fn key(self) -> &'static str {
        match self {
            Section::Cpu => "cpu",
            Section::Gpu => "gpu",
            Section::Ram => "ram",
            Section::Disk => "disk",
            Section::Net => "net",
            Section::Claude => "claude",
        }
    }

    pub fn from_key(k: &str) -> Option<Section> {
        [Section::Cpu, Section::Gpu, Section::Ram, Section::Disk, Section::Net, Section::Claude].into_iter().find(|s| s.key() == k)
    }
}

/// What a metric measures. In the taskbar grid, each kind is a column, so a CPU value and the matching
/// GPU value line up underneath each other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Usage,
    Clock,
    MemClock,
    Temp,
    Power,
    Memory,
    Fan,
    Disk,
    /// Network throughput. Not a taskbar column: the Net row lays its values out by position, like the disks.
    Net,
    /// Claude usage: likewise laid out by position.
    Claude,
}

impl Kind {
    pub const ALL: [Kind; 10] = [Kind::Usage, Kind::Clock, Kind::Temp, Kind::Power, Kind::Memory, Kind::MemClock, Kind::Fan, Kind::Disk, Kind::Net, Kind::Claude];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Usage => "usage",
            Kind::Clock => "clock",
            Kind::MemClock => "memclock",
            Kind::Temp => "temp",
            Kind::Power => "power",
            Kind::Memory => "vram", // key kept from when this column was GPU-only, so saved layouts still load
            Kind::Fan => "fan",
            Kind::Disk => "disk",
            Kind::Net => "net",
            Kind::Claude => "claude",
        }
    }

    pub fn from_key(k: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|c| c.key() == k)
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Usage => "Usage",
            Kind::Clock => "Clock",
            Kind::MemClock => "Mem clock",
            Kind::Temp => "Temp",
            Kind::Power => "Power",
            Kind::Memory => "Memory",
            Kind::Fan => "Fan",
            Kind::Disk => "Disk",
            Kind::Net => "Network",
            Kind::Claude => "Claude",
        }
    }

    /// The widest value this column realistically shows. Columns reserve this much room so the widget never
    /// changes size (or shifts its columns) as the numbers change.
    pub fn template(self, fahrenheit: bool, disk_style: &str) -> &'static str {
        match self {
            Kind::Usage | Kind::Fan => "100%",
            Kind::Clock => "9.99 GHz",
            Kind::MemClock => "99.99 GHz",
            Kind::Temp => {
                if fahrenheit {
                    "199\u{00B0}F"
                } else {
                    "100\u{00B0}C"
                }
            }
            Kind::Power => "999 W",
            Kind::Memory => "99.9 / 999 GB",
            Kind::Disk => disk_template(disk_style, false),
            Kind::Net => "99.9 MB/s",
            Kind::Claude => "5h 100%",
        }
    }
}

pub const ROW_KEYS: &[&str] = &["cpu", "gpu", "ram", "disk", "net", "claude"];
pub const COL_KEYS: &[&str] = &["usage", "clock", "temp", "power", "vram", "memclock", "fan", "disk"];

pub struct MetricDef {
    pub id: &'static str,
    pub section: Section,
    /// Long name used in the flyout and settings.
    pub name: &'static str,
    /// Which taskbar column this metric belongs to.
    pub kind: Kind,
}

pub const METRICS: &[MetricDef] = &[
    MetricDef { id: "cpu.usage", section: Section::Cpu, name: "Usage", kind: Kind::Usage },
    MetricDef { id: "cpu.clock", section: Section::Cpu, name: "Clock", kind: Kind::Clock },
    MetricDef { id: "cpu.temp", section: Section::Cpu, name: "Temperature", kind: Kind::Temp },
    MetricDef { id: "cpu.power", section: Section::Cpu, name: "Power", kind: Kind::Power },
    MetricDef { id: "gpu.usage", section: Section::Gpu, name: "Usage", kind: Kind::Usage },
    MetricDef { id: "gpu.temp", section: Section::Gpu, name: "Temperature", kind: Kind::Temp },
    MetricDef { id: "gpu.power", section: Section::Gpu, name: "Power", kind: Kind::Power },
    MetricDef { id: "gpu.core_clock", section: Section::Gpu, name: "Core clock", kind: Kind::Clock },
    MetricDef { id: "gpu.mem_clock", section: Section::Gpu, name: "Memory clock", kind: Kind::MemClock },
    MetricDef { id: "gpu.vram", section: Section::Gpu, name: "VRAM", kind: Kind::Memory },
    MetricDef { id: "gpu.fan", section: Section::Gpu, name: "Fan", kind: Kind::Fan },
    MetricDef { id: "ram.usage", section: Section::Ram, name: "Usage", kind: Kind::Usage },
    MetricDef { id: "ram.used", section: Section::Ram, name: "Used", kind: Kind::Memory },
    MetricDef { id: "net.down", section: Section::Net, name: "Download", kind: Kind::Net },
    MetricDef { id: "net.up", section: Section::Net, name: "Upload", kind: Kind::Net },
    MetricDef { id: "claude.five_hour", section: Section::Claude, name: "5-hour usage", kind: Kind::Claude },
    MetricDef { id: "claude.five_reset", section: Section::Claude, name: "5-hour reset", kind: Kind::Claude },
    MetricDef { id: "claude.weekly", section: Section::Claude, name: "Weekly usage", kind: Kind::Claude },
    MetricDef { id: "claude.week_reset", section: Section::Claude, name: "Weekly reset", kind: Kind::Claude },
    MetricDef { id: "claude.week_model", section: Section::Claude, name: "Weekly, one model", kind: Kind::Claude },
    MetricDef { id: "claude.context", section: Section::Claude, name: "Context window", kind: Kind::Claude },
    MetricDef { id: "claude.cost", section: Section::Claude, name: "Session cost", kind: Kind::Claude },
];

/// Position in the catalog; used to keep user-selected lists in a stable order.
pub fn order(id: &str) -> usize {
    METRICS.iter().position(|m| m.id == id).unwrap_or(usize::MAX)
}

pub fn def(id: &str) -> Option<&'static MetricDef> {
    METRICS.iter().find(|m| m.id == id)
}

/// GPUs on the taskbar: the ones the user chose, or the first (discrete) card if they chose none.
pub fn taskbar_gpus<'a>(cfg: &Config, snap: &'a Snapshot) -> Vec<&'a GpuStats> {
    let chosen: Vec<&GpuStats> = snap.gpus.iter().filter(|g| cfg.gpus_pinned.contains(&g.key)).collect();
    if chosen.is_empty() {
        snap.gpus.first().into_iter().collect()
    } else {
        chosen
    }
}

/// GPUs in the flyout: all of them except the ones the user hid.
pub fn flyout_gpus<'a>(cfg: &Config, snap: &'a Snapshot) -> Vec<&'a GpuStats> {
    snap.gpus.iter().filter(|g| !cfg.gpus_hidden.contains(&g.key)).collect()
}

/// "GPU" when a single card is shown, otherwise "GPU1", "GPU2", ... in display order.
pub fn gpu_label(shown: usize, index: usize) -> String {
    if shown <= 1 {
        "GPU".to_string()
    } else {
        format!("GPU{}", index + 1)
    }
}

fn temp(c: f32, cfg: &Config) -> String {
    if cfg.fahrenheit {
        format!("{:.0}\u{00B0}F", c * 9.0 / 5.0 + 32.0)
    } else {
        format!("{c:.0}\u{00B0}C")
    }
}

fn clock(mhz: f32) -> String {
    if mhz >= 1000.0 {
        format!("{:.2} GHz", mhz / 1000.0)
    } else {
        format!("{mhz:.0} MHz")
    }
}

fn gib(b: u64) -> f64 {
    b as f64 / (1024.0 * 1024.0 * 1024.0)
}

/// Splits a formatted value into its number part and its unit, so the unit can be drawn smaller and muted:
/// "4.49 GHz" -> ("4.49", "GHz"), "45%" -> ("45", "%"), "12.2 / 31 GB" -> ("12.2 / 31", "GB"), "C: 67%" -> ("C: 67", "%").
/// The flag says whether a space separated them. Text with no digits ("n/a") has no unit.
pub fn split_unit(text: &str) -> (&str, Option<(&str, bool)>) {
    let Some(last_digit) = text.rfind(|c: char| c.is_ascii_digit()) else { return (text, None) };
    let (num, rest) = text.split_at(last_digit + 1);
    let unit = rest.trim();
    if unit.is_empty() {
        (num, None)
    } else {
        (num, Some((unit, rest.starts_with(char::is_whitespace))))
    }
}

/// A transfer rate. "bytes": KB/s, MB/s, GB/s (1024-based, like file sizes). "bits": Kbps, Mbps, Gbps (1000-based,
/// like link speeds). Each unit switches over just before it would need a fourth digit.
fn rate(bytes_per_s: f32, unit: &str) -> String {
    if unit == "bits" {
        let bits = bytes_per_s * 8.0;
        if bits >= 999.5e6 {
            format!("{:.2} Gbps", bits / 1e9)
        } else if bits >= 99.95e6 {
            format!("{:.0} Mbps", bits / 1e6)
        } else if bits >= 999.5e3 {
            format!("{:.1} Mbps", bits / 1e6)
        } else {
            format!("{:.0} Kbps", bits / 1e3)
        }
    } else {
        const KB: f32 = 1024.0;
        const MB: f32 = KB * 1024.0;
        const GB: f32 = MB * 1024.0;
        if bytes_per_s >= 999.5 * MB {
            format!("{:.2} GB/s", bytes_per_s / GB)
        } else if bytes_per_s >= 99.95 * MB {
            format!("{:.0} MB/s", bytes_per_s / MB)
        } else if bytes_per_s >= 999.5 * KB {
            format!("{:.1} MB/s", bytes_per_s / MB)
        } else {
            format!("{:.0} KB/s", bytes_per_s / KB)
        }
    }
}

/// The widest network value, for reserving column room so the widget doesn't resize as speeds change.
fn net_template(unit: &str) -> &'static str {
    if unit == "bits" { "99.9 Mbps" } else { "99.9 MB/s" }
}

/// "2h 14m", "3d 4h", "9m": how long until a limit resets.
pub fn countdown(secs: i64) -> String {
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3_600, secs % 3_600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{}m", m.max(1))
    }
}

/// The number behind a CPU metric.
pub fn raw(id: &str, snap: &Snapshot) -> Option<f32> {
    match id {
        "cpu.usage" => snap.cpu.usage_percent,
        "cpu.clock" => snap.cpu.clock_mhz,
        "cpu.temp" => snap.cpu.temp_c,
        "cpu.power" => snap.cpu.power_w,
        _ => None,
    }
}

/// The number behind a GPU metric (VRAM: bytes in use).
pub fn gpu_raw(id: &str, g: &GpuStats) -> Option<f32> {
    match id {
        "gpu.usage" => g.usage_percent,
        "gpu.temp" => g.temp_c,
        "gpu.power" => g.power_w,
        "gpu.core_clock" => g.core_mhz,
        "gpu.mem_clock" => g.mem_mhz,
        "gpu.vram" => g.vram_used.map(|b| b as f32),
        "gpu.fan" => g.fan_percent,
        _ => None,
    }
}

/// Writes a CPU or GPU number (as [`raw`] / [`gpu_raw`] give it) with its unit.
pub fn format_raw(id: &str, v: f32, cfg: &Config) -> String {
    match id {
        "cpu.clock" | "gpu.core_clock" | "gpu.mem_clock" => clock(v),
        "cpu.temp" | "gpu.temp" => temp(v, cfg),
        "cpu.power" | "gpu.power" => format!("{v:.0} W"),
        "gpu.vram" => format!("{:.1} GB", gib(v as u64)),
        _ => format!("{v:.0}%"),
    }
}

/// Formatted value for a CPU, RAM, network or Claude metric, or None when the sensor isn't available (the UI hides it).
pub fn value(id: &str, snap: &Snapshot, cfg: &Config) -> Option<String> {
    let c = &snap.claude;
    let now = crate::sensors::claude::now_secs();
    Some(match id {
        "claude.five_hour" => format!("{:.0}%", c.five_hour_now(now)?),
        "claude.five_reset" => countdown(c.five_hour_left(now)?),
        "claude.weekly" => format!("{:.0}%", c.weekly_now(now)?),
        "claude.week_reset" => countdown(c.weekly_left(now)?),
        "claude.week_model" => format!("{:.0}%", c.week_model_now(now)?.1),
        "claude.context" => format!("{:.0}%", c.context_pct?),
        "claude.cost" => format!("${:.2}", c.cost_usd?),
        "cpu.usage" | "cpu.clock" | "cpu.temp" | "cpu.power" => format_raw(id, raw(id, snap)?, cfg),
        "ram.usage" => format!("{:.0}%", snap.ram?.percent),
        "net.down" => rate(snap.net.total(&cfg.net_adapters).0, &cfg.net_unit),
        "net.up" => rate(snap.net.total(&cfg.net_adapters).1, &cfg.net_unit),
        "ram.used" => {
            let r = snap.ram?;
            format!("{:.1} / {:.0} GB", gib(r.used_bytes), gib(r.total_bytes))
        }
        _ => return None,
    })
}

/// Formatted value of a GPU metric for one specific GPU.
pub fn gpu_value(id: &str, g: &GpuStats, cfg: &Config) -> Option<String> {
    Some(match id {
        "gpu.vram" => {
            let (used, total) = (gib(g.vram_used?), gib(g.vram_total?));
            // Integrated graphics reserve well under a gigabyte: keep a decimal so it doesn't read "0 GB".
            if total < 10.0 { format!("{used:.1} / {total:.1} GB") } else { format!("{used:.1} / {total:.0} GB") }
        }
        _ => format_raw(id, gpu_raw(id, g)?, cfg),
    })
}

/// Short form for the taskbar, where space is tight (VRAM shows just the used GB).
pub fn short_value(id: &str, snap: &Snapshot, cfg: &Config) -> Option<String> {
    value(id, snap, cfg)
}

pub fn gpu_short(id: &str, g: &GpuStats, cfg: &Config) -> Option<String> {
    match id {
        "gpu.vram" => Some(format!("{:.1} GB", gib(g.vram_used?))),
        _ => gpu_value(id, g, cfg),
    }
}

/// A disk's volume name, or a generic one for unlabeled volumes.
pub fn disk_label(d: &DiskStats) -> &str {
    if !d.label.is_empty() {
        &d.label
    } else if d.removable {
        "Removable Disk"
    } else {
        "Local Disk"
    }
}

/// "C:  Windows": drive letter plus the volume name.
pub fn disk_name(d: &DiskStats) -> String {
    format!("{}  {}", d.root, disk_label(d))
}

/// `text` with every digit as a 9. Digits are the same width in the taskbar font, so this measures like the widest
/// value with the same number of digits: a column reserves exactly that, with no spare room for a digit it won't show.
fn widest_like(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_digit() { '9' } else { c }).collect()
}

/// The widest disk text a column realistically shows (`prefixed`: led by a drive letter, as in the combined row).
pub fn disk_template(style: &str, prefixed: bool) -> &'static str {
    match (style, prefixed) {
        ("percent", false) => "100%",
        ("percent", true) => "C: 100%",
        ("free", false) => "999 GB",
        ("free", true) => "C: 999 GB",
        (_, false) => "999 / 999 GB",
        (_, true) => "C: 999 / 999 GB",
    }
}

/// A disk's space as text. `short` drops the word "free" for the taskbar.
pub fn disk_text(d: &DiskStats, style: &str, short: bool) -> String {
    let (div, unit) = if d.total >= 1u64 << 40 { (1024f64.powi(4), "TB") } else { (1024f64.powi(3), "GB") };
    let total = d.total as f64 / div;
    // Whole numbers for big disks, one decimal for small ones.
    let num = |b: u64| {
        let v = b as f64 / div;
        if total >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }
    };
    match style {
        "percent" => format!("{:.0}%", d.fraction() * 100.0),
        "free" if short => format!("{} {unit}", num(d.free)),
        "free" => format!("{} {unit} free", num(d.free)),
        _ => format!("{} / {} {unit}", num(d.used()), num(d.total)),
    }
}

pub use crate::ui::icons::Arrow;

/// One row of the taskbar grid: a section label and one optional value per column of its block.
pub struct GridRow {
    /// Whose icon leads the row (the disk icon for drive rows).
    pub section: Section,
    /// Row label: "CPU", "GPU", "RAM", or a drive letter.
    pub label: String,
    pub cells: Vec<Option<String>>,
    /// Widest value each of this row's cells may show (used when the block's columns aren't shared).
    pub templates: Vec<String>,
    /// A lone arrow icon instead of the section's icon (the split network rows).
    pub arrow: Option<Arrow>,
}

/// Up to two rows sharing the same columns. (A taskbar is only tall enough for two lines of text, so a third
/// row starts a second block to the right.)
pub struct GridBlock {
    /// True: every row uses the block's common columns (`templates`). False: each row spaces its own values.
    pub shared: bool,
    /// For each shared column, the widest values it may show. Columns reserve room for these, so the widget keeps
    /// its size (and its columns stay put) as the numbers change.
    pub templates: Vec<Vec<&'static str>>,
    pub rows: Vec<GridRow>,
}

/// Kinds that have at least one pinned metric, in the user's column order.
pub fn visible_kinds(cfg: &Config) -> Vec<Kind> {
    cfg.col_order
        .iter()
        .filter_map(|k| Kind::from_key(k))
        // Only the kinds the hardware rows line up by: disk, network and Claude values sit in their own order.
        .filter(|&k| cfg.pinned.iter().filter_map(|i| def(i)).any(|d| d.kind == k && matches!(d.section, Section::Cpu | Section::Gpu | Section::Ram)))
        .collect()
}

pub fn section_pinned(cfg: &Config, s: Section) -> bool {
    if s == Section::Disk {
        return !cfg.disks_pinned.is_empty();
    }
    cfg.pinned.iter().filter_map(|i| def(i)).any(|d| d.section == s)
}

/// Where a taskbar row's data comes from.
enum Src<'a> {
    Sec(Section),
    /// One GPU row (with its "GPU" / "GPU1" / "GPU2" label).
    Gpu(&'a GpuStats, String),
    /// One row for a single disk (the "split" layout).
    Disk(&'a DiskStats),
    /// One row listing every pinned disk (the "combined" layout).
    Disks(Vec<&'a DiskStats>),
    /// The network row: download and upload speeds.
    Net,
    /// The Claude usage row.
    Claude,
    /// The download speed as a row of its own (the "split" network layout).
    NetDown,
    /// The upload speed as a row of its own.
    NetUp,
}

impl Src<'_> {
    /// Rows whose values don't line up by metric kind (they carry their own arrows or drive letters).
    fn positional(&self) -> bool {
        matches!(self, Src::Disk(_) | Src::Disks(_) | Src::Net | Src::NetDown | Src::NetUp | Src::Claude)
    }
}

/// The taskbar widget's contents laid out as a grid, two rows per block in the order the user arranged:
/// sections (CPU, GPU, RAM) and the disks, either one row each or one combined row.
///
/// Rows made only of hardware metrics are aligned by metric kind (every block column is one kind, and a
/// missing value leaves a blank cell). A block that contains a disk row has no common kinds to line up, so its
/// values are aligned by position instead, starting right after each row's label.
pub fn widget_grid(cfg: &Config, snap: &Snapshot) -> Vec<GridBlock> {
    // Some(None) = pinned but no data right now; None = not pinned.
    let cell = |section: Section, kind: Kind| -> Option<Option<String>> {
        let d = METRICS.iter().find(|m| m.section == section && m.kind == kind && cfg.pinned.iter().any(|p| p == m.id))?;
        Some(short_value(d.id, snap, cfg))
    };
    let has_value = |s: Section, k: Kind| matches!(cell(s, k), Some(Some(_)));
    // The same, for one specific GPU (GPU metrics are per card).
    let gpu_cell = |g: &GpuStats, kind: Kind| -> Option<Option<String>> {
        let d = METRICS.iter().find(|m| m.section == Section::Gpu && m.kind == kind && cfg.pinned.iter().any(|p| p == m.id))?;
        Some(gpu_short(d.id, g, cfg))
    };
    let gpu_has = |g: &GpuStats, k: Kind| matches!(gpu_cell(g, k), Some(Some(_)));
    let order: Vec<Kind> = cfg.col_order.iter().filter_map(|k| Kind::from_key(k)).collect();
    let template = |k: Kind| k.template(cfg.fahrenheit, &cfg.disk_style);

    // Row sources in the user's row order; "disk" expands to the pinned, connected disks.
    let mut srcs: Vec<Src> = Vec::new();
    for key in &cfg.row_order {
        match Section::from_key(key) {
            Some(Section::Disk) => {
                let pinned: Vec<&DiskStats> = snap.disks.iter().filter(|d| cfg.disks_pinned.contains(&d.root)).collect();
                if cfg.disk_layout == "split" {
                    srcs.extend(pinned.into_iter().map(Src::Disk));
                } else if !pinned.is_empty() {
                    srcs.push(Src::Disks(pinned));
                }
            }
            Some(Section::Claude) => {
                if section_pinned(cfg, Section::Claude) {
                    srcs.push(Src::Claude);
                }
            }
            Some(Section::Net) => {
                let pinned = |id: &str| cfg.pinned.iter().any(|p| p == id);
                if cfg.net_layout == "split" {
                    if pinned("net.down") {
                        srcs.push(Src::NetDown);
                    }
                    if pinned("net.up") {
                        srcs.push(Src::NetUp);
                    }
                } else if section_pinned(cfg, Section::Net) {
                    srcs.push(Src::Net);
                }
            }
            Some(Section::Gpu) => {
                let shown = taskbar_gpus(cfg, snap);
                let n = shown.len();
                for (i, g) in shown.into_iter().enumerate() {
                    if Kind::ALL.iter().any(|&k| gpu_has(g, k)) {
                        srcs.push(Src::Gpu(g, gpu_label(n, i)));
                    }
                }
            }
            Some(s) if Kind::ALL.iter().any(|&k| has_value(s, k)) => srcs.push(Src::Sec(s)),
            _ => {}
        }
    }

    // Two rows per block (a taskbar fits two lines of text).
    let mut groups: Vec<Vec<Src>> = Vec::new();
    for src in srcs {
        match groups.last_mut() {
            Some(g) if g.len() < 2 => g.push(src),
            _ => groups.push(vec![src]),
        }
    }

    groups
        .into_iter()
        .map(|g| {
            if !g.iter().any(|s| s.positional()) {
                // Hardware only: one column per metric kind, shared by the rows.
                let kinds: Vec<Kind> = order
                    .iter()
                    .copied()
                    .filter(|&k| {
                        g.iter().any(|src| match src {
                            Src::Sec(s) => has_value(*s, k),
                            Src::Gpu(gpu, _) => gpu_has(gpu, k),
                            _ => false,
                        })
                    })
                    .collect();
                let rows = g
                    .iter()
                    .filter_map(|src| match src {
                        Src::Sec(s) => Some(GridRow { section: *s, label: s.label().to_string(), cells: kinds.iter().map(|&k| cell(*s, k).flatten()).collect(), templates: Vec::new(), arrow: None }),
                        Src::Gpu(gpu, label) => Some(GridRow {
                            section: Section::Gpu,
                            label: label.clone(),
                            cells: kinds.iter().map(|&k| gpu_cell(gpu, k).flatten()).collect(),
                            templates: Vec::new(),
                            arrow: None,
                        }),
                        _ => None,
                    })
                    .collect();
                return GridBlock { shared: true, templates: kinds.iter().map(|&k| vec![template(k)]).collect(), rows };
            }

            // A block with a disk row: each row's values are laid out left to right after its label.
            let items: Vec<Vec<(String, String)>> = g
                .iter()
                .map(|src| match src {
                    Src::Sec(s) => order.iter().filter_map(|&k| cell(*s, k).flatten().map(|t| (t, template(k).to_string()))).collect(),
                    Src::Gpu(gpu, _) => order.iter().filter_map(|&k| gpu_cell(gpu, k).flatten().map(|t| (t, template(k).to_string()))).collect(),
                    Src::Disk(d) => {
                        let t = disk_text(d, &cfg.disk_style, true);
                        vec![(t.clone(), widest_like(&t))]
                    }
                    // Arrows say which is which; the template is the widest speed so the row doesn't resize.
                    // Each value says which window it is for ("5h", "7d"); the template is the widest it gets.
                    Src::Claude => [
                        ("claude.five_hour", "5h ", "5h 100%"),
                        ("claude.five_reset", "5h \u{21BB} ", "5h \u{21BB} 9h 59m"),
                        ("claude.weekly", "7d ", "7d 100%"),
                        ("claude.week_reset", "7d \u{21BB} ", "7d \u{21BB} 6d 23h"),
                        ("claude.context", "ctx ", "ctx 100%"),
                        ("claude.cost", "", "$99.99"),
                    ]
                    .into_iter()
                    .filter(|(id, _, _)| cfg.pinned.iter().any(|p| p == id))
                    .filter_map(|(id, prefix, template)| Some((format!("{prefix}{}", value(id, snap, cfg)?), template.to_string())))
                    .chain(
                        // The weekly window of one model, named by the model ("7d Fable 0%").
                        cfg.pinned
                            .iter()
                            .any(|p| p == "claude.week_model")
                            .then(|| {
                                let (name, _) = snap.claude.week_model_now(crate::sensors::claude::now_secs())?;
                                Some((format!("7d {name} {}", value("claude.week_model", snap, cfg)?), "7d Sonnet 100%".to_string()))
                            })
                            .flatten(),
                    )
                    .collect(),
                    // A row of its own is named by its label and arrow icon ("Down"/"Up"), so the value is just the speed.
                    Src::NetDown | Src::NetUp => {
                        let id = if matches!(src, Src::NetDown) { "net.down" } else { "net.up" };
                        value(id, snap, cfg).map(|v| (v, net_template(&cfg.net_unit).to_string())).into_iter().collect()
                    }
                    Src::Net => [("net.down", "\u{2193}"), ("net.up", "\u{2191}")]
                        .into_iter()
                        .filter(|(id, _)| cfg.pinned.iter().any(|p| p == id))
                        .filter_map(|(id, arrow)| {
                            let v = value(id, snap, cfg)?;
                            Some((format!("{arrow} {v}"), format!("{arrow} {}", net_template(&cfg.net_unit))))
                        })
                        .collect(),
                    // The combined row names each drive, since the cells carry no column heading.
                    Src::Disks(v) => v
                        .iter()
                        .map(|d| {
                            let t = format!("{} {}", d.root, disk_text(d, &cfg.disk_style, true));
                            let w = widest_like(&t);
                            (t, w)
                        })
                        .collect(),
                })
                .collect();
            let rows = g
                .iter()
                .zip(items)
                .map(|(src, row)| {
                    let (section, label) = match src {
                        Src::Sec(s) => (*s, s.label().to_string()),
                        Src::Gpu(_, label) => (Section::Gpu, label.clone()),
                        Src::Disk(d) => (Section::Disk, d.root.clone()),
                        Src::Disks(_) => (Section::Disk, Section::Disk.label().to_string()),
                        Src::Net => (Section::Net, Section::Net.label().to_string()),
                        Src::Claude => (Section::Claude, Section::Claude.label().to_string()),
                        Src::NetDown => (Section::Net, "Down".to_string()),
                        Src::NetUp => (Section::Net, "Up".to_string()),
                    };
                    let (texts, templates): (Vec<String>, Vec<String>) = row.into_iter().unzip();
                    let arrow = match src {
                        Src::NetDown => Some(Arrow::Down),
                        Src::NetUp => Some(Arrow::Up),
                        _ => None,
                    };
                    GridRow { section, label, cells: texts.into_iter().map(Some).collect(), templates, arrow }
                })
                .collect();
            GridBlock { shared: false, templates: Vec::new(), rows }
        })
        .collect()
}

/// Fill amount (0..1) for metrics that get a progress bar in the flyout.
pub fn fraction(id: &str, snap: &Snapshot) -> Option<f32> {
    let f = match id {
        "cpu.usage" => snap.cpu.usage_percent? / 100.0,
        "ram.usage" => snap.ram?.percent / 100.0,
        "claude.five_hour" => snap.claude.five_hour_now(crate::sensors::claude::now_secs())? / 100.0,
        "claude.weekly" => snap.claude.weekly_now(crate::sensors::claude::now_secs())? / 100.0,
        "claude.week_model" => snap.claude.week_model_now(crate::sensors::claude::now_secs())?.1 / 100.0,
        "claude.context" => snap.claude.context_pct? / 100.0,
        _ => return None,
    };
    Some(f.clamp(0.0, 1.0))
}

/// Progress-bar fill (0..1) for a GPU metric.
pub fn gpu_fraction(id: &str, g: &GpuStats) -> Option<f32> {
    let f = match id {
        "gpu.usage" => g.usage_percent? / 100.0,
        "gpu.vram" => g.vram_used? as f32 / g.vram_total? as f32,
        _ => return None,
    };
    Some(f.clamp(0.0, 1.0))
}

pub struct RowData {
    pub label: String,
    pub value: String,
    pub frac: Option<f32>,
    /// Draw the bar in the warning color (a nearly full disk).
    pub hot: bool,
    /// Lowest and highest so far (CPU and GPU rows), shown beside the current value.
    pub range: Option<(String, String)>,
}

/// Whose lows and highs a card shows, for its reset button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    Cpu,
    /// Index into the snapshot's graphics cards.
    Gpu(usize),
}

pub struct Card {
    pub section: Section,
    pub title: String,
    pub subtitle: String,
    pub rows: Vec<RowData>,
    /// Optional hint shown under the rows (clicking it opens settings).
    pub note: Option<&'static str>,
    /// Set for cards with current / min / max columns.
    pub reset: Option<Device>,
}

fn range_text(ranges: &Ranges, device: &str, id: &str, cfg: &Config) -> (String, String) {
    match ranges.get(device, id) {
        Some(r) => (format_raw(id, r.min, cfg), format_raw(id, r.max, cfg)),
        None => ("\u{2013}".to_string(), "\u{2013}".to_string()),
    }
}

/// Cards for the flyout: one per section, containing the metrics the user enabled that have data.
pub fn flyout_cards(cfg: &Config, snap: &Snapshot, cpu_name: &str, ranges: &Ranges) -> Vec<Card> {
    let mut cards = Vec::new();
    for (section, title) in [(Section::Cpu, "CPU"), (Section::Gpu, "GPU"), (Section::Ram, "Memory"), (Section::Net, "Network"), (Section::Claude, "Claude")] {
        if section == Section::Gpu {
            // One card per shown GPU, labelled GPU1 / GPU2 when there is more than one.
            let shown = flyout_gpus(cfg, snap);
            let n = shown.len();
            for (i, g) in shown.into_iter().enumerate() {
                let rows: Vec<RowData> = cfg
                    .flyout
                    .iter()
                    .filter_map(|id| {
                        let d = def(id).filter(|d| d.section == Section::Gpu)?;
                        let now = gpu_raw(id, g)?;
                        // The columns are narrow: VRAM shows what is in use, with the card's total beside its name.
                        let label = match (d.id, g.vram_total) {
                            ("gpu.vram", Some(total)) => format!("{} ({:.0} GB)", d.name, gib(total).max(1.0)),
                            _ => d.name.to_string(),
                        };
                        let range = Some(range_text(ranges, &crate::ranges::gpu_device(&g.key), d.id, cfg));
                        Some(RowData { label, value: format_raw(d.id, now, cfg), frac: gpu_fraction(id, g).filter(|_| cfg.cpu_gpu_bars), hot: false, range })
                    })
                    .collect();
                if !rows.is_empty() {
                    let reset = snap.gpus.iter().position(|x| x.key == g.key).map(Device::Gpu);
                    cards.push(Card { section: Section::Gpu, title: gpu_label(n, i), subtitle: g.name.clone(), rows, note: None, reset });
                }
            }
            continue;
        }
        let mut rows = Vec::new();
        for id in &cfg.flyout {
            let Some(d) = def(id) else { continue };
            if d.section != section {
                continue;
            }
            if let Some(value) = value(id, snap, cfg) {
                let label = match (id.as_str(), snap.claude.week_model.as_ref()) {
                    ("claude.week_model", Some((model, _))) => format!("Weekly ({model})"),
                    _ => d.name.to_string(),
                };
                let range = (section == Section::Cpu).then(|| range_text(ranges, crate::ranges::CPU, d.id, cfg));
                let frac = fraction(id, snap).filter(|_| section != Section::Cpu || cfg.cpu_gpu_bars);
                rows.push(RowData { label, value, frac, hot: false, range });
            }
        }
        if rows.is_empty() {
            // Claude usage that is switched on but has nothing to show yet: say why, and where to fix it.
            let wanted = cfg.flyout.iter().any(|id| def(id).is_some_and(|d| d.section == Section::Claude));
            if section == Section::Claude && wanted {
                use crate::sensors::claude::Cli;
                let note = match snap.claude.cli {
                    Cli::Missing => "Claude Code wasn't found. Click for details.",
                    Cli::NoLimits => "No usage limits: Claude Code isn't signed in with a plan. Click for details.",
                    Cli::Failed => "Couldn't read Claude usage. Click for details.",
                    Cli::Checking | Cli::Idle | Cli::Ok => "Reading Claude usage...",
                };
                cards.push(Card { section, title: title.to_string(), subtitle: String::new(), rows, note: Some(note), reset: None });
            }
            continue;
        }
        let subtitle = match section {
            Section::Claude => snap.claude.model.clone().unwrap_or_default(),
            Section::Cpu => cpu_name.to_string(),
            Section::Gpu | Section::Ram | Section::Disk | Section::Net => String::new(),
        };
        let wants_driver = cfg.flyout.iter().chain(&cfg.pinned).any(|i| i == "cpu.temp" || i == "cpu.power");
        let note = (section == Section::Cpu
            && wants_driver
            && snap.pawn == Some(crate::sensors::cpu_pawnio::Unavailable::NotInstalled))
        .then_some("Temperature and power need the PawnIO driver. Click here to set it up.");
        let reset = (section == Section::Cpu).then_some(Device::Cpu);
        cards.push(Card { section, title: title.to_string(), subtitle, rows, note, reset });
    }

    // Disks: every connected local drive except the ones the user hid.
    let shown: Vec<&DiskStats> = snap.disks.iter().filter(|d| !cfg.disks_hidden.contains(&d.root)).collect();
    if cfg.disk_layout == "split" {
        // Each disk is its own section, with the detail a CPU or GPU card has.
        for d in shown {
            let f = d.fraction();
            let rows = vec![
                RowData { label: "Usage".to_string(), value: disk_text(d, "percent", false), frac: Some(f), hot: f >= 0.9, range: None },
                RowData { label: "Used".to_string(), value: disk_text(d, "used_total", false), frac: None, hot: false, range: None },
                RowData { label: "Free".to_string(), value: disk_text(d, "free", true), frac: None, hot: false, range: None },
            ];
            cards.push(Card { section: Section::Disk, title: d.root.clone(), subtitle: disk_label(d).to_string(), rows, note: None, reset: None });
        }
    } else if !shown.is_empty() {
        let rows: Vec<RowData> = shown
            .iter()
            .map(|d| RowData { label: disk_name(d), value: disk_text(d, &cfg.disk_style, false), frac: Some(d.fraction()), hot: d.fraction() >= 0.9, range: None })
            .collect();
        cards.push(Card { section: Section::Disk, title: "Disks".to_string(), subtitle: String::new(), rows, note: None, reset: None });
    }
    cards
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_rates_switch_units_before_a_fourth_digit() {
        assert_eq!(rate(0.0, "bytes"), "0 KB/s");
        assert_eq!(rate(845.0 * 1024.0, "bytes"), "845 KB/s");
        assert_eq!(rate(1000.0 * 1024.0, "bytes"), "1.0 MB/s");
        assert_eq!(rate(12.34 * 1048576.0, "bytes"), "12.3 MB/s");
        assert_eq!(rate(150.0 * 1048576.0, "bytes"), "150 MB/s");
        assert_eq!(rate(1.5 * 1073741824.0, "bytes"), "1.50 GB/s");
    }

    #[test]
    fn bit_rates_use_decimal_units() {
        assert_eq!(rate(0.0, "bits"), "0 Kbps");
        // 125,000 bytes/s is exactly one megabit.
        assert_eq!(rate(125_000.0, "bits"), "1.0 Mbps");
        assert_eq!(rate(1_250_000.0, "bits"), "10.0 Mbps");
        assert_eq!(rate(25_000_000.0, "bits"), "200 Mbps");
        assert_eq!(rate(125_000_000.0, "bits"), "1.00 Gbps");
        assert_eq!(rate(12_500.0, "bits"), "100 Kbps");
    }

    #[test]
    fn digits_measure_as_nines() {
        assert_eq!(widest_like("C: 67%"), "C: 99%");
        assert_eq!(widest_like("238 / 465 GB"), "999 / 999 GB");
    }

    #[test]
    fn values_split_into_number_and_unit() {
        assert_eq!(split_unit("4.49 GHz"), ("4.49", Some(("GHz", true))));
        assert_eq!(split_unit("45%"), ("45", Some(("%", false))));
        assert_eq!(split_unit("50\u{00B0}C"), ("50", Some(("\u{00B0}C", false))));
        assert_eq!(split_unit("38 W"), ("38", Some(("W", true))));
        assert_eq!(split_unit("12.2 / 31 GB"), ("12.2 / 31", Some(("GB", true))));
        assert_eq!(split_unit("C: 67%"), ("C: 67", Some(("%", false))));
        assert_eq!(split_unit("\u{2193} 1.2 MB/s"), ("\u{2193} 1.2", Some(("MB/s", true))));
        assert_eq!(split_unit("waiting for sensors"), ("waiting for sensors", None));
        assert_eq!(split_unit("42"), ("42", None));
    }
}
