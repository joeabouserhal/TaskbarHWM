//! The lowest and highest reading of each CPU and GPU metric since the app started, or since the last reset.
//!
//! The sampler records every reading, whether or not the flyout is open; the flyout only reads and resets.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use crate::metrics::{self, Section, METRICS};
use crate::sensors::Snapshot;

/// The device name of the processor; graphics cards use [`gpu_device`].
pub const CPU: &str = "cpu";

pub fn gpu_device(key: &str) -> String {
    format!("gpu:{key}")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f32,
    pub max: f32,
}

#[derive(Clone, Default)]
pub struct Ranges {
    devices: HashMap<String, HashMap<&'static str, Range>>,
}

impl Ranges {
    fn add(&mut self, device: &str, id: &'static str, v: f32) {
        if !v.is_finite() {
            return;
        }
        if !self.devices.contains_key(device) {
            self.devices.insert(device.to_string(), HashMap::new());
        }
        if let Some(metrics) = self.devices.get_mut(device) {
            let r = metrics.entry(id).or_insert(Range { min: v, max: v });
            r.min = r.min.min(v);
            r.max = r.max.max(v);
        }
    }

    /// Takes in one reading. A metric that has no value this time keeps what it had.
    pub fn record(&mut self, snap: &Snapshot) {
        for m in METRICS {
            match m.section {
                Section::Cpu => {
                    if let Some(v) = metrics::raw(m.id, snap) {
                        self.add(CPU, m.id, v);
                    }
                }
                Section::Gpu => {
                    for g in &snap.gpus {
                        if let Some(v) = metrics::gpu_raw(m.id, g) {
                            self.add(&gpu_device(&g.key), m.id, v);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn get(&self, device: &str, id: &str) -> Option<Range> {
        self.devices.get(device)?.get(id).copied()
    }

    /// Forgets one device's lows and highs.
    pub fn reset(&mut self, device: &str) {
        self.devices.remove(device);
    }
}

static RANGES: LazyLock<Mutex<Ranges>> = LazyLock::new(Default::default);

pub fn record(snap: &Snapshot) {
    if let Ok(mut r) = RANGES.lock() {
        r.record(snap);
    }
}

pub fn current() -> Ranges {
    RANGES.lock().map(|r| r.clone()).unwrap_or_default()
}

/// Starts a device over from the reading on screen, so the columns don't go blank until the next sample.
pub fn restart(device: &str, now: &Snapshot) {
    if let Ok(mut r) = RANGES.lock() {
        r.reset(device);
        r.record(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::gpu::GpuStats;

    fn snap(cpu_temp: f32, gpu_temp: f32) -> Snapshot {
        let mut s = Snapshot::default();
        s.cpu.temp_c = Some(cpu_temp);
        s.gpus = vec![GpuStats { key: "Card".into(), temp_c: Some(gpu_temp), ..Default::default() }];
        s
    }

    #[test]
    fn keeps_the_lowest_and_highest_reading_per_device() {
        let mut r = Ranges::default();
        for (c, g) in [(50.0, 40.0), (71.0, 35.0), (44.0, 62.0)] {
            r.record(&snap(c, g));
        }
        assert_eq!(r.get(CPU, "cpu.temp"), Some(Range { min: 44.0, max: 71.0 }));
        assert_eq!(r.get(&gpu_device("Card"), "gpu.temp"), Some(Range { min: 35.0, max: 62.0 }));
        assert_eq!(r.get(CPU, "cpu.power"), None); // never read
    }

    #[test]
    fn a_missing_reading_changes_nothing_and_reset_is_per_device() {
        let mut r = Ranges::default();
        r.record(&snap(50.0, 40.0));
        r.record(&Snapshot::default());
        assert_eq!(r.get(CPU, "cpu.temp"), Some(Range { min: 50.0, max: 50.0 }));
        r.reset(CPU);
        assert_eq!(r.get(CPU, "cpu.temp"), None);
        assert!(r.get(&gpu_device("Card"), "gpu.temp").is_some());
    }
}
