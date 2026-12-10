mod adlx;
mod kmt;
mod nvml;

use super::pdh::{Counter, Query};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Dxgi::*;

#[derive(Clone, Debug, Default)]
pub struct GpuStats {
    pub name: String,
    /// Stable id used to remember which GPUs the user chose (the adapter name, with " #2" for a second identical card).
    pub key: String,
    /// Integrated graphics (shares system memory) as opposed to a discrete card.
    pub integrated: bool,
    pub vendor: Vendor,
    pub usage_percent: Option<f32>,
    pub temp_c: Option<f32>,
    pub power_w: Option<f32>,
    pub core_mhz: Option<f32>,
    pub mem_mhz: Option<f32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub fan_percent: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vendor {
    #[default]
    Other,
    Nvidia,
    Amd,
    Intel,
}

struct Adapter {
    name: String,
    key: String,
    integrated: bool,
    /// Vendor-neutral kernel telemetry (temperature) for this adapter, when the driver supports it.
    kmt: Option<kmt::KmtAdapter>,
    vendor: Vendor,
    luid: (u32, i32),
    dedicated: u64,
    /// Index into the NVML device list when this adapter is an NVIDIA GPU we can query.
    nv_index: Option<usize>,
    /// Index into the ADLX GPU list when this adapter is an AMD GPU we can query.
    adlx_index: Option<usize>,
}

const RETRY_BASE: Duration = Duration::from_secs(10);
const RETRY_MAX: Duration = Duration::from_secs(600);

pub struct GpuSampler {
    /// Kept to ask whether the set of adapters has changed since (a driver update, a GPU reset or a hot-plug).
    factory: Option<IDXGIFactory1>,
    /// Consecutive samples in which a vendor library (NVML / ADLX) gave nothing for a GPU it should know.
    failing: u32,
    built: Instant,
    /// How long to wait before starting over again when the last start-over did not help; it doubles each time.
    retry_wait: Duration,
    /// Dev override: rebuild every this many seconds (HWM_GPU_REBUILD_SECS), to exercise the rebuild.
    force_every: Option<Duration>,
    adapters: Vec<Adapter>,
    nvml: Option<nvml::Nvml>,
    adlx: Option<adlx::Adlx>,
    q: Option<Query>,
    engine: Option<Counter>,
    vram: Option<Counter>,
}

fn luid_key(l: (u32, i32)) -> String {
    format!("luid_0x{:08X}_0x{:08X}", l.1 as u32, l.0)
}

fn luid_of(instance: &str) -> Option<String> {
    let l = instance.find("luid_")?;
    Some(instance[l..].split("_phys").next()?.to_string())
}

impl GpuSampler {
    pub fn new() -> GpuSampler {
        let nvml = nvml::Nvml::load();
        let mut adapters = Vec::new();
        let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>().ok() };
        unsafe {
            if let Some(f) = &factory {
                let mut i = 0;
                while let Ok(a) = f.EnumAdapters1(i) {
                    i += 1;
                    let Ok(d) = a.GetDesc1() else { continue };
                    if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                        continue;
                    }
                    let end = d.Description.iter().position(|&c| c == 0).unwrap_or(128);
                    let vendor = match d.VendorId {
                        0x10DE => Vendor::Nvidia,
                        0x1002 | 0x1022 => Vendor::Amd,
                        0x8086 => Vendor::Intel,
                        _ => Vendor::Other,
                    };
                    let name = String::from_utf16_lossy(&d.Description[..end]);
                    adapters.push(Adapter {
                        key: name.clone(),
                        name,
                        // Integrated GPUs reserve only a sliver of dedicated memory and borrow system RAM.
                        integrated: (d.DedicatedVideoMemory as u64) < (1u64 << 30),
                        kmt: None,
                        vendor,
                        luid: (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart),
                        dedicated: d.DedicatedVideoMemory as u64,
                        nv_index: None,
                        adlx_index: None,
                    });
                }
            }
        }
        // Pair DXGI NVIDIA adapters with NVML devices: by name first, then by order.
        if let Some(n) = &nvml {
            let mut used = vec![false; n.names().len()];
            for a in adapters.iter_mut().filter(|a| a.vendor == Vendor::Nvidia) {
                let pos = n
                    .names()
                    .iter()
                    .enumerate()
                    .position(|(i, nm)| !used[i] && *nm == a.name)
                    .or_else(|| used.iter().position(|u| !u));
                if let Some(p) = pos {
                    used[p] = true;
                    a.nv_index = Some(p);
                }
            }
        }
        // Same for AMD adapters and ADLX GPUs (the library is only loaded when there is an AMD adapter).
        let adlx = if adapters.iter().any(|a| a.vendor == Vendor::Amd) { adlx::Adlx::load() } else { None };
        if let Some(x) = &adlx {
            let list = x.gpus();
            let mut used = vec![false; list.len()];
            for a in adapters.iter_mut().filter(|a| a.vendor == Vendor::Amd) {
                let pos = list
                    .iter()
                    .enumerate()
                    .position(|(i, (nm, integ))| !used[i] && *nm == a.name && *integ == a.integrated)
                    .or_else(|| list.iter().enumerate().position(|(i, (nm, _))| !used[i] && *nm == a.name));
                if let Some(p) = pos {
                    used[p] = true;
                    a.adlx_index = Some(p);
                }
            }
        }
        // Discrete cards first (GPU 1), integrated graphics after; DXGI order within each group.
        adapters.sort_by_key(|a| a.integrated);
        // Two identical cards would share a name: keep the keys unique.
        for i in 1..adapters.len() {
            let dup = adapters[..i].iter().filter(|b| b.name == adapters[i].name).count();
            if dup > 0 {
                adapters[i].key = format!("{} #{}", adapters[i].name, dup + 1);
            }
        }
        if let Some(k) = kmt::Kmt::load() {
            for a in adapters.iter_mut() {
                a.kmt = k.adapter(a.luid.0, a.luid.1);
            }
        }
        let q = Query::new();
        let (engine, vram) = match &q {
            Some(q) => {
                let e = q.add(r"\GPU Engine(*)\Utilization Percentage");
                let v = q.add(r"\GPU Adapter Memory(*)\Dedicated Usage");
                q.collect();
                (e, v)
            }
            None => (None, None),
        };
        let force_every = std::env::var("HWM_GPU_REBUILD_SECS").ok().and_then(|v| v.parse::<u64>().ok()).map(Duration::from_secs);
        GpuSampler { factory, failing: 0, built: Instant::now(), retry_wait: RETRY_BASE, force_every, adapters, nvml, adlx, q, engine, vram }
    }

    /// Whether what was set up at the start no longer matches the machine.
    ///
    /// A driver update (or a GPU reset) replaces the vendor libraries and the adapters themselves, so the handles, the
    /// adapter ids and the performance counters held here go stale and every reading disappears. Starting over from
    /// scratch is what restarting the app does, so this does the same: when Windows says the adapters changed, when
    /// a vendor library has gone quiet, or when no GPU was found at all (a driver that is still being installed).
    ///
    /// `Some(true)` means the reason is a problem that a start-over may not fix (so repeats back off), `Some(false)`
    /// that Windows reported a real change.
    fn needs_rebuild(&self) -> Option<bool> {
        let age = self.built.elapsed();
        if self.force_every.is_some_and(|d| age >= d) {
            return Some(false);
        }
        // Windows has noticed the adapters changed.
        if self.factory.as_ref().is_some_and(|f| !unsafe { f.IsCurrent() }.as_bool()) && age >= Duration::from_secs(2) {
            return Some(false);
        }
        // Nothing found: try again now and then, in case the driver was missing for a moment.
        if (self.adapters.is_empty() || self.factory.is_none()) && age >= self.retry_wait.min(Duration::from_secs(30)) {
            return Some(true);
        }
        // A vendor library that returns nothing for a card it knew: three samples in a row.
        (self.failing >= 3 && age >= self.retry_wait).then_some(true)
    }

    pub fn sample(&mut self) -> Vec<GpuStats> {
        if let Some(unhealthy) = self.needs_rebuild() {
            let wait = if unhealthy { (self.retry_wait * 2).min(RETRY_MAX) } else { RETRY_BASE };
            let force_every = self.force_every;
            // Release the old vendor libraries first, so the new ones are loaded fresh rather than reusing the old mapping.
            self.nvml = None;
            self.adlx = None;
            self.adapters.clear();
            self.q = None;
            self.factory = None;
            *self = GpuSampler::new();
            self.retry_wait = wait;
            self.force_every = force_every;
        }
        // Generic fallback data (any vendor): usage per adapter and dedicated VRAM use.
        let mut usage: HashMap<String, f32> = HashMap::new();
        let mut vram: HashMap<String, u64> = HashMap::new();
        if let Some(q) = &self.q {
            if q.collect() {
                if let Some(c) = &self.engine {
                    // Sum per (adapter, engine type), then take the busiest engine type: what Task Manager shows.
                    let mut per: HashMap<(String, String), f64> = HashMap::new();
                    for (inst, v) in c.array() {
                        if let (Some(luid), Some(t)) = (luid_of(&inst), inst.find("engtype_")) {
                            *per.entry((luid, inst[t + 8..].to_string())).or_default() += v;
                        }
                    }
                    for ((luid, _), v) in per {
                        let e = usage.entry(luid).or_default();
                        *e = e.max(v as f32);
                    }
                }
                if let Some(c) = &self.vram {
                    for (inst, v) in c.array() {
                        if let Some(luid) = luid_of(&inst) {
                            *vram.entry(luid).or_default() += v as u64;
                        }
                    }
                }
            }
        }

        let mut failed = false;
        let out: Vec<GpuStats> = self
            .adapters
            .iter()
            .map(|a| {
                let key = luid_key(a.luid);
                let mut g = GpuStats {
                    name: a.name.clone(),
                    key: a.key.clone(),
                    integrated: a.integrated,
                    vendor: a.vendor,
                    usage_percent: usage.get(&key).map(|v| v.clamp(0.0, 100.0)),
                    vram_used: vram.get(&key).copied(),
                    vram_total: (a.dedicated > 0).then_some(a.dedicated),
                    ..Default::default()
                };
                // Vendor DLL data overrides the generic values where available.
                if let (Some(n), Some(i)) = (&self.nvml, a.nv_index) {
                    let s = n.read(i);
                    g.usage_percent = s.usage.or(g.usage_percent);
                    g.temp_c = s.temp_c;
                    g.power_w = s.power_w;
                    g.core_mhz = s.core_mhz;
                    g.mem_mhz = s.mem_mhz;
                    g.vram_used = s.vram_used.or(g.vram_used);
                    g.vram_total = s.vram_total.or(g.vram_total);
                    g.fan_percent = s.fan_percent;
                    failed |= s.usage.is_none() && s.temp_c.is_none() && s.core_mhz.is_none();
                }
                if let (Some(x), Some(i)) = (&self.adlx, a.adlx_index) {
                    let s = x.read(i);
                    g.usage_percent = s.usage.or(g.usage_percent);
                    g.temp_c = s.temp_c;
                    g.power_w = s.power_w;
                    g.core_mhz = s.core_mhz;
                    g.mem_mhz = s.mem_mhz;
                    failed |= s.usage.is_none() && s.temp_c.is_none() && s.core_mhz.is_none();
                }
                // An NVIDIA card whose library is missing: it may only be mid-update, so look again later.
                failed |= a.vendor == Vendor::Nvidia && self.nvml.is_none();
                // Any driver that reports it through the graphics kernel (AMD, Intel, ...) gets a temperature too.
                if g.temp_c.is_none() {
                    g.temp_c = a.kmt.as_ref().and_then(|k| k.temperature_c());
                }
                g
            })
            .collect();
        self.failing = if failed { self.failing + 1 } else { 0 };
        if !failed && !out.is_empty() {
            self.retry_wait = RETRY_BASE;
        }
        out
    }
}
