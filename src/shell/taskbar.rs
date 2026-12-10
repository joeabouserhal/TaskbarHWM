//! Where the taskbar's own buttons are, so the widget can sit in free space instead of on top of them.
//!
//! The Windows 11 taskbar draws its buttons itself (they are not windows), but it describes them to accessibility tools
//! through UI Automation. A background thread asks for that description every couple of seconds and keeps, for every
//! taskbar, the stretches of it that are taken (the Start button, the app icons, the notification area). The widget
//! picks a free stretch wide enough for itself: the far left when the icons are centered, or next to the notification
//! area when they are left-aligned.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_APP};

/// Posted to the controller window when a taskbar's buttons have moved.
pub const WM_TASKBAR: u32 = WM_APP + 5;

const SCAN_EVERY: Duration = Duration::from_millis(1500);

/// The taskbars to watch (their window handles), set by the widget.
static TRAYS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
/// For each taskbar, the taken stretches along it as (left, right) screen pixels, sorted and not overlapping.
static TAKEN: Mutex<Option<HashMap<isize, Vec<(i32, i32)>>>> = Mutex::new(None);
static STARTED: AtomicBool = AtomicBool::new(false);

/// Tells the scanner which taskbars to look at.
pub fn watch(trays: &[HWND]) {
    if let Ok(mut t) = TRAYS.lock() {
        *t = trays.iter().map(|h| h.0 as isize).collect();
    }
}

/// The taken stretches of `tray` as last seen; empty until the first scan finishes.
pub fn taken(tray: HWND) -> Vec<(i32, i32)> {
    TAKEN.lock().ok().and_then(|m| m.as_ref().and_then(|m| m.get(&(tray.0 as isize)).cloned())).unwrap_or_default()
}

/// Starts the scanner thread (once). `notify` is told whenever something moved.
pub fn start(notify: isize) {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut scanner: Option<Scanner> = None;
        loop {
            std::thread::sleep(SCAN_EVERY);
            let trays: Vec<isize> = TRAYS.lock().map(|t| t.clone()).unwrap_or_default();
            if trays.is_empty() {
                continue;
            }
            if scanner.is_none() {
                scanner = Scanner::new();
            }
            let Some(s) = scanner.as_ref() else { continue };
            let mut changed = false;
            let mut seen = HashMap::new();
            for t in trays {
                let hwnd = HWND(t as *mut _);
                if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    continue;
                }
                if let Some(spans) = s.scan(hwnd) {
                    seen.insert(t, spans);
                }
            }
            if let Ok(mut m) = TAKEN.lock() {
                if m.as_ref() != Some(&seen) {
                    changed = true;
                    *m = Some(seen);
                }
            }
            if changed {
                unsafe {
                    let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_TASKBAR, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
}

struct Scanner {
    ui: IUIAutomation,
    request: IUIAutomationCacheRequest,
    all: IUIAutomationCondition,
}

// Control types that are layout containers rather than buttons or text.
const PANE: i32 = 50033;
const WINDOW: i32 = 50032;
const GROUP: i32 = 50026;

impl Scanner {
    fn new() -> Option<Scanner> {
        unsafe {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let request = ui.CreateCacheRequest().ok()?;
            for p in [UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId] {
                request.AddProperty(p).ok()?;
            }
            let all = ui.CreateTrueCondition().ok()?;
            Some(Scanner { ui, request, all })
        }
    }

    /// The taken stretches of one taskbar, in one round trip to Explorer.
    fn scan(&self, tray: HWND) -> Option<Vec<(i32, i32)>> {
        unsafe {
            let root = self.ui.ElementFromHandle(tray).ok()?;
            let found = root.FindAllBuildCache(TreeScope_Descendants, &self.all, &self.request).ok()?;
            let mut spans = Vec::new();
            for i in 0..found.Length().ok()? {
                let e = found.GetElement(i).ok()?;
                let kind = e.CachedControlType().ok()?.0;
                if matches!(kind, PANE | WINDOW | GROUP) {
                    continue;
                }
                let r = e.CachedBoundingRectangle().ok()?;
                if r.right > r.left && r.bottom > r.top {
                    spans.push((r.left, r.right));
                }
            }
            Some(merge(spans))
        }
    }
}

/// Sorted, with touching and overlapping stretches joined.
fn merge(mut spans: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    spans.sort();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for (l, r) in spans {
        match out.last_mut() {
            Some(last) if l <= last.1 => last.1 = last.1.max(r),
            _ => out.push((l, r)),
        }
    }
    out
}

/// Where the widget's left edge goes on a taskbar spanning `left..right`, given the taken stretches and the width
/// `need` it must have free.
///
/// The first free stretch that is wide enough wins. At the far left (icons centered) it starts at the edge; behind
/// other items it starts right after them (a Widgets button), except next to the notification area, where it is
/// pushed up against it so it doesn't shift every time an app opens. With nothing wide enough, it takes the far left.
pub fn slot_x(left: i32, right: i32, taken: &[(i32, i32)], need: i32) -> i32 {
    let mut free: Vec<(i32, i32)> = Vec::new();
    let mut cursor = left;
    for &(l, r) in taken {
        let (l, r) = (l.max(left), r.min(right));
        if r <= l {
            continue;
        }
        if l - cursor >= need {
            free.push((cursor, l));
        }
        cursor = cursor.max(r);
    }
    if right - cursor >= need {
        free.push((cursor, right));
    }
    match free.first() {
        None => left,
        Some(&(start, _)) if start <= left => start,
        Some(&(start, end)) => {
            if free.len() == 1 {
                end - need
            } else {
                start
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A 2560 px taskbar. Notification area on the right, from 2314.
    const TRAY: (i32, i32) = (0, 2560);

    #[test]
    fn touching_stretches_join() {
        assert_eq!(merge(vec![(50, 60), (0, 10), (10, 20), (15, 30)]), [(0, 30), (50, 60)]);
    }

    #[test]
    fn centered_icons_leave_the_far_left_free() {
        let taken = [(994, 1567), (2314, 2560)];
        assert_eq!(slot_x(TRAY.0, TRAY.1, &taken, 400), 0);
    }

    #[test]
    fn left_aligned_icons_push_the_widget_up_against_the_notification_area() {
        let taken = [(0, 600), (2314, 2560)];
        assert_eq!(slot_x(TRAY.0, TRAY.1, &taken, 400), 2314 - 400);
    }

    #[test]
    fn a_widgets_button_at_the_far_left_is_stepped_over() {
        let taken = [(0, 150), (994, 1567), (2314, 2560)];
        assert_eq!(slot_x(TRAY.0, TRAY.1, &taken, 400), 150);
    }

    #[test]
    fn a_widget_too_wide_for_the_left_moves_to_the_other_side_of_the_icons() {
        let taken = [(300, 900), (2314, 2560)];
        assert_eq!(slot_x(TRAY.0, TRAY.1, &taken, 800), 2314 - 800);
    }

    #[test]
    fn when_nothing_fits_it_takes_the_far_left() {
        let taken = [(100, 1200), (1300, 2560)];
        assert_eq!(slot_x(TRAY.0, TRAY.1, &taken, 400), 0);
    }

    #[test]
    fn before_the_first_scan_it_stays_at_the_left() {
        assert_eq!(slot_x(TRAY.0, TRAY.1, &[], 400), 0);
    }

    #[test]
    fn other_displays_use_their_own_coordinates() {
        let taken = [(2560 + 600, 2560 + 1300), (2560 + 1800, 2560 + 1920)];
        assert_eq!(slot_x(2560, 2560 + 1920, &taken, 500), 2560);
    }
}
