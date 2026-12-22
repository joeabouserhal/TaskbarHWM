//! The flyout that opens above the taskbar widget: acrylic backdrop, a dashboard page with one card per
//! hardware section, and the settings pages (see [`settings`]) where the user picks what to show and how it looks.
//!
//! Drawing is immediate-mode: each frame the page layout runs against a `Painter`, which both draws the
//! controls and records their clickable regions. A dry run (no device context) measures the content first.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Vector2;

use super::fonts;
use super::gpu_surface::{GpuGfx, GpuSurface};
use super::theme::Theme;
use super::widget::WM_CONFIG;
use crate::metrics::Device;
use crate::ranges;
use crate::config::{self, Config};
use crate::metrics::{self, Card, Section, METRICS};
use crate::sensors::cpu_pawnio::Unavailable;
use crate::sensors::disk::DiskStats;
use crate::sensors::Snapshot;
use crate::sensors::claude::{ClaudeStats, Link};
use crate::shell::autostart;
use crate::shell::claude_setup;
use crate::shell::displays;
use crate::shell::setup::{self, SetupState};

mod settings;

// Layout, in DIPs.
const WIDTH: f32 = 360.0;
/// Cards with current / min / max: the width of each of the three columns, and the height of their heading row.
const VAL_COL_W: f32 = 72.0;
const COLS_H: f32 = 20.0;
/// Settings: a navigation column on the left and the page beside it.
const SETTINGS_WIDTH: f32 = CONTENT_X + settings::CONTENT_W + PAD;
const NAV_W: f32 = 156.0;
const NAV_ITEM_H: f32 = 34.0;
const CONTENT_X: f32 = PAD + NAV_W + PAD;
const PAD: f32 = 12.0;
const CARD_PAD: f32 = 14.0;
const HEADER_H: f32 = 40.0;
const BODY_TOP: f32 = PAD + HEADER_H;
const CARD_TITLE_H: f32 = 24.0;
const ROW_H: f32 = 24.0;
const BAR_EXTRA: f32 = 8.0;
const NOTE_H: f32 = 32.0;
const CARD_GAP: f32 = 8.0;
const CARD_RADIUS: f32 = 8.0;
const GAP_ABOVE_TASKBAR: f32 = 12.0;
const SCREEN_MARGIN: f32 = 16.0;
const SLIDE: f32 = 20.0;
const ANIM: Duration = Duration::from_millis(220);
const TIMER_ANIM: usize = 1;
/// Blinks the cursor in the font search box.
const TIMER_CARET: usize = 2;
const WHEEL_STEP: f32 = 48.0;
const CHIP_H: f32 = 28.0;

pub struct OpenParams<'a> {
    /// Left edge of the widget, in screen pixels.
    pub anchor_x: i32,
    /// Top edge of the taskbar, in screen pixels.
    pub taskbar_top: i32,
    pub scale: f32,
    pub widget: HWND,
    pub snap: &'a Snapshot,
    pub theme: Theme,
    pub dwrite: &'a IDWriteFactory,
    /// Open straight on the settings page (first-run welcome).
    pub settings: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Dashboard,
    Settings,
}

/// The dashboard is a compact column; settings use a wider two-column grid.
fn page_width(p: Page) -> f32 {
    match p {
        Page::Dashboard => WIDTH,
        Page::Settings => SETTINGS_WIDTH,
    }
}

/// The pages of the settings window, listed in its navigation column: how the app behaves and looks, then one page for
/// each kind of metric, then About.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Appearance,
    Widget,
    Cpu,
    Gpu,
    Memory,
    Disks,
    Network,
    Claude,
    About,
}

/// The icon beside a page's name or a section's heading: a Segoe Fluent Icons glyph, or the one drawn for a metric.
enum Mark {
    Glyph(&'static str),
    Section(Section),
}

impl Tab {
    const ALL: [Tab; 10] = [Tab::General, Tab::Appearance, Tab::Widget, Tab::Cpu, Tab::Gpu, Tab::Memory, Tab::Disks, Tab::Network, Tab::Claude, Tab::About];
    const METRICS: [Tab; 6] = [Tab::Cpu, Tab::Gpu, Tab::Memory, Tab::Disks, Tab::Network, Tab::Claude];

    fn label(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Appearance => "Appearance",
            Tab::Widget => "Widget",
            Tab::Cpu => "CPU",
            Tab::Gpu => "GPU",
            Tab::Memory => "Memory",
            Tab::Disks => "Disks",
            Tab::Network => "Network",
            Tab::Claude => "Claude",
            Tab::About => "About",
        }
    }

    fn icon(self) -> Mark {
        match self {
            Tab::General => Mark::Glyph("\u{E713}"),
            Tab::Appearance => Mark::Glyph("\u{E771}"),
            Tab::Widget => Mark::Glyph("\u{E90E}"),
            Tab::Cpu => Mark::Section(Section::Cpu),
            Tab::Gpu => Mark::Section(Section::Gpu),
            Tab::Memory => Mark::Section(Section::Ram),
            Tab::Disks => Mark::Section(Section::Disk),
            Tab::Network => Mark::Section(Section::Net),
            Tab::Claude => Mark::Section(Section::Claude),
            Tab::About => Mark::Glyph("\u{E946}"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Flyout,
    Pinned,
}

/// Which strip of reorderable chips: the widget's rows (CPU/GPU/RAM) or its columns (usage/clock/...).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Rows,
    Cols,
}

/// A chip being dragged. `x` is the mouse position (DIPs), `grab` the mouse offset inside the chip.
#[derive(Clone, Copy)]
struct Drag {
    list: ListKind,
    from: usize,
    grab: f32,
    x: f32,
}

#[derive(Clone, Copy)]
enum Action {
    /// Pressing a chip starts a drag (handled on mouse-down, not on click).
    Chip(ListKind, usize),
    OpenSettings,
    Back,
    /// Switch the settings page to this tab.
    Tab(Tab),
    /// Show the list of fonts.
    PickFont,
    /// Use font `index` of the installed ones (0 = the system font).
    SetFont(usize),
    /// Open the settings page on this tab (from a note on the dashboard).
    OpenTab(Tab),
    /// Add TaskbarHWM to Claude Code's status line, or take it out again.
    ClaudeConnect,
    ClaudeDisconnect,
    /// How often Claude usage is read, in minutes.
    ClaudePoll(u32),
    /// Show the widget on every display (and any added later), or on the displays currently connected.
    DisplayAll(bool),
    /// Toggle display `index` (into the live display list) for the widget.
    DisplayToggle(usize),
    /// Move the widget to another display while a fullscreen app covers it.
    FullscreenMove(bool),
    /// Which display it moves to: `index` into the live display list, or None for any free one.
    FullscreenDisplay(Option<usize>),
    /// Open the folder that holds config.toml.
    OpenFolder,
    /// Open the project page in the browser.
    OpenUrl,
    /// Start a device's min and max over.
    ResetRanges(Device),
    Toggle(&'static str, Target),
    Fahrenheit(bool),
    Interval(u32),
    Tint(u32),
    /// Widget text size +/- 1.
    FontStep(i32),
    /// Taskbar row labels: "icon", "text" or "both".
    Labels(&'static str),
    /// Taskbar row labels in a badge, or plain.
    Badge(bool),
    /// Progress bars on the CPU and GPU cards of the flyout.
    CpuGpuBars(bool),
    /// Toggle disk `index` (into the live disk list) for the flyout or the taskbar.
    DiskToggle(usize, Target),
    /// How disk space is shown: "used_total", "percent" or "free".
    DiskStyle(&'static str),
    /// "combined" (one Disks section) or "split" (a section per disk).
    DiskLayout(&'static str),
    /// Show network speeds as "bytes" or "bits" per second.
    NetUnit(&'static str),
    /// Network on the taskbar: "combined" (one row) or "split" (download and upload as separate rows).
    NetLayout(&'static str),
    /// Toggle network adapter `index` (into the live adapter list) in or out of the speed totals.
    NetAdapter(usize),
    /// Toggle graphics card `index` (into the live GPU list) for the flyout or the taskbar.
    GpuToggle(usize, Target),
    /// Widget column spacing +/- 1.
    GapStep(i32),
    Autostart(bool),
    InstallPawn,
}

struct Hit {
    r: D2D_RECT_F,
    a: Action,
}

struct Fmts {
    title: IDWriteTextFormat,
    card_title: IDWriteTextFormat,
    label: IDWriteTextFormat,
    value: IDWriteTextFormat,
    /// The unit after a value ("GHz", "%"): smaller than the value, same right edge.
    unit: IDWriteTextFormat,
    subtitle: IDWriteTextFormat,
    small: IDWriteTextFormat,
    seg: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    note: IDWriteTextFormat,
    status: IDWriteTextFormat,
    value_c: IDWriteTextFormat,
    /// Left-aligned label that ends in an ellipsis when it doesn't fit (long volume names).
    row_label: IDWriteTextFormat,
    /// Settings: the heading over a group, a setting's name and the line about it (both end in an ellipsis).
    group: IDWriteTextFormat,
    row_title: IDWriteTextFormat,
    desc: IDWriteTextFormat,
    icon_small: IDWriteTextFormat,
}

// Field order matters: the surface must drop before the device that created it.
struct Fly {
    hwnd: HWND,
    widget: HWND,
    surface: GpuSurface,
    _gfx: GpuGfx,
    fmts: Fmts,
    cpu_name: String,
    snap: Snapshot,
    theme: Theme,
    scale: f32,
    x: i32,
    final_y: i32,
    taskbar_top: i32,
    max_h_dip: f32,
    opened: Instant,
    page: Page,
    /// Which tab of the settings page is showing.
    tab: Tab,
    /// The Font setting `fmts` were made for.
    font: String,
    /// The list of fonts is open, over the Appearance page.
    picking: bool,
    /// What has been typed to narrow the list down.
    query: String,
    /// Whether the cursor in the search box is in the visible half of its blink.
    caret: bool,
    /// Installed fonts, read the first time the list is opened.
    fonts: Rc<Vec<String>>,
    /// Formats for writing font names in their own font, made as they come into view.
    samples: RefCell<HashMap<String, IDWriteTextFormat>>,
    /// The last thing that went wrong when connecting Claude Code, shown on the Claude page.
    claude_msg: Option<String>,
    /// What the page shows for the connection until the next reading confirms it (so a click feels instant).
    claude_link: Option<Link>,
    scroll: f32,
    max_scroll: f32,
    mouse: Option<(f32, f32)>,
    tracking: bool,
    hits: Vec<Hit>,
    elevated: bool,
    autostart: bool,
    autostart_msg: Option<String>,
    pawn_msg: Option<String>,
    dwrite: IDWriteFactory,
    drag: Option<Drag>,
    /// Where the dragged chip would land, as painted last (index in the final order).
    drag_target: Option<usize>,
}

thread_local! {
    static FLY: RefCell<Option<Fly>> = const { RefCell::new(None) };
    static LAST_CLOSED: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub fn is_open() -> bool {
    FLY.with(|f| f.try_borrow().map(|b| b.is_some()).unwrap_or(true))
}

/// Opens the flyout, or closes it if it's already open.
pub fn toggle(p: OpenParams) {
    if is_open() {
        close(false);
        return;
    }
    // The click that just closed the flyout (by taking focus away) must not reopen it.
    if LAST_CLOSED.with(|c| c.get()).is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
        return;
    }
    if let Err(e) = open(p) {
        eprintln!("flyout failed to open: {e}");
        close(false);
    }
}

/// Opens the flyout on its settings page, switching an already open flyout over to it.
pub fn show_settings(mut p: OpenParams) {
    close(false);
    p.settings = true;
    if let Err(e) = open(p) {
        eprintln!("flyout failed to open: {e}");
        close(false);
    }
}

pub fn update(snap: &Snapshot) {
    with_fly(|f| {
        f.snap = snap.clone();
        if f.claude_link == Some(f.snap.claude.link) {
            f.claude_link = None;
        }
        f.render();
    });
}

fn with_fly(f: impl FnOnce(&mut Fly)) {
    FLY.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(fly) = g.as_mut() {
                f(fly);
            }
        }
    });
}

pub fn close(by_deactivate: bool) {
    let fly = FLY.with(|f| f.try_borrow_mut().ok().and_then(|mut b| b.take()));
    if let Some(f) = fly {
        let hwnd = f.hwnd;
        drop(f); // release the swapchain before the window goes away
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        if by_deactivate {
            LAST_CLOSED.with(|c| c.set(Some(Instant::now())));
        }
        // Give the GPU/composition memory back to the OS.
        crate::sensors::trim_working_set();
    }
}

fn make_fmt(dw: &IDWriteFactory, family: PCWSTR, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        Ok(f)
    }
}

fn make_fmts(dw: &IDWriteFactory, font: &str) -> Result<Fmts> {
    let (text_family, title_family) = (fonts::text_family(font), fonts::title_family(font));
    let text = PCWSTR(text_family.as_ptr());
    let fm = Fmts {
        title: make_fmt(dw, PCWSTR(title_family.as_ptr()), 18.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        card_title: make_fmt(dw, text, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        label: make_fmt(dw, text, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        value: make_fmt(dw, text, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        unit: make_fmt(dw, text, 10.5, DWRITE_FONT_WEIGHT_NORMAL)?,
        subtitle: make_fmt(dw, text, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        small: make_fmt(dw, text, 11.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        seg: make_fmt(dw, text, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        icon: make_fmt(dw, w!("Segoe Fluent Icons"), 16.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        note: make_fmt(dw, text, 11.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        status: make_fmt(dw, text, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        value_c: make_fmt(dw, text, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        row_label: make_fmt(dw, text, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        group: make_fmt(dw, text, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        row_title: make_fmt(dw, text, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        desc: make_fmt(dw, text, 11.5, DWRITE_FONT_WEIGHT_NORMAL)?,
        icon_small: make_fmt(dw, w!("Segoe Fluent Icons"), 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
    };
    unsafe {
        fm.value.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        fm.unit.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        fm.subtitle.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        for f in [&fm.subtitle, &fm.row_label, &fm.row_title, &fm.desc] {
            let ellipsis = dw.CreateEllipsisTrimmingSign(f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &ellipsis)?;
        }
        fm.note.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        fm.note.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        for f in [&fm.small, &fm.seg, &fm.icon, &fm.icon_small, &fm.value_c] {
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        }
    }
    Ok(fm)
}

/// Top edge of the display holding this point. Screen coordinates are negative on a display above the main one.
fn screen_top(x: i32, y: i32) -> i32 {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let monitor = MonitorFromPoint(windows::Win32::Foundation::POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut mi);
    }
    mi.rcMonitor.top
}

fn open(p: OpenParams) -> Result<()> {
    // Opening the flyout is a good moment for fresh Claude numbers (the poller ignores this when it just read them).
    crate::sensors::claude::request_refresh();
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let class = w!("TaskbarHWM.Flyout");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&wc); // fails harmlessly if already registered

        let start_page = if p.settings { Page::Settings } else { Page::Dashboard };
        let w_px = (page_width(start_page) * p.scale).ceil() as i32;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            class,
            w!("TaskbarHWM Flyout"),
            WS_POPUP,
            0,
            0,
            w_px,
            200,
            None,
            None,
            Some(hinst.into()),
            None,
        )?;

        // Translucent acrylic, rounded corners, theme-matched frame.
        super::backdrop::apply(hwnd, p.theme.dark, config::get().tint);

        let gfx = GpuGfx::new()?;
        let surface = GpuSurface::new(&gfx, hwnd, w_px as u32, 200, 96.0 * p.scale)?;
        let gap = GAP_ABOVE_TASKBAR * p.scale;
        let mut fly = Fly {
            hwnd,
            widget: p.widget,
            surface,
            _gfx: gfx,
            fmts: make_fmts(p.dwrite, &config::get().font)?,
            font: config::get().font,
            picking: false,
            query: String::new(),
            caret: true,
            fonts: Rc::default(),
            samples: RefCell::default(),
            cpu_name: crate::sensors::cpu::cpu_name(),
            snap: p.snap.clone(),
            theme: p.theme,
            scale: p.scale,
            x: p.anchor_x,
            final_y: p.taskbar_top - 200,
            taskbar_top: p.taskbar_top,
            max_h_dip: ((p.taskbar_top - screen_top(p.anchor_x, p.taskbar_top)) as f32 - gap - SCREEN_MARGIN * p.scale) / p.scale,
            opened: Instant::now(),
            page: start_page,
            tab: Tab::General,
            claude_msg: None,
            claude_link: None,
            scroll: 0.0,
            max_scroll: 0.0,
            mouse: None,
            tracking: false,
            hits: Vec::new(),
            elevated: IsUserAnAdmin().as_bool(),
            autostart: autostart::is_enabled(),
            autostart_msg: None,
            pawn_msg: None,
            dwrite: p.dwrite.clone(),
            drag: None,
            drag_target: None,
        };
        fly.render(); // sizes the window to its content
        fly.apply_pos();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), TIMER_ANIM, 16, None);
        FLY.with(|f| *f.borrow_mut() = Some(fly));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Painter: draws controls and records hit regions.
// ---------------------------------------------------------------------------------------------

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

struct Painter<'a> {
    dc: Option<&'a ID2D1DeviceContext>,
    brush: Option<ID2D1SolidColorBrush>,
    t: Theme,
    fm: &'a Fmts,
    mouse: Option<(f32, f32)>,
    scroll: f32,
    body_bottom: f32,
    width: f32,
    in_body: bool,
    /// Where formats for font names are kept (None when only measuring).
    samples: Option<&'a RefCell<HashMap<String, IDWriteTextFormat>>>,
    hits: Vec<Hit>,
    dw: &'a IDWriteFactory,
    drag: Option<Drag>,
    drag_target: Option<usize>,
}

impl<'a> Painter<'a> {
    fn new(dc: Option<&'a ID2D1DeviceContext>, t: Theme, fm: &'a Fmts, dw: &'a IDWriteFactory, drag: Option<Drag>, mouse: Option<(f32, f32)>, scroll: f32, body_bottom: f32, width: f32) -> Self {
        let brush = dc.and_then(|d| unsafe { d.CreateSolidColorBrush(&t.text, None).ok() });
        Painter { dc, brush, t, fm, mouse, scroll, body_bottom, width, in_body: false, samples: None, hits: Vec::new(), dw, drag, drag_target: None }
    }

    /// Content coordinates -> window coordinates.
    fn map(&self, r: D2D_RECT_F) -> D2D_RECT_F {
        if self.in_body {
            let dy = BODY_TOP - self.scroll;
            rect(r.left, r.top + dy, r.right, r.bottom + dy)
        } else {
            r
        }
    }

    fn visible(&self, r: &D2D_RECT_F) -> bool {
        !self.in_body || (r.bottom > BODY_TOP && r.top < self.body_bottom)
    }

    fn hovered(&self, r: D2D_RECT_F) -> bool {
        let Some((mx, my)) = self.mouse else { return false };
        if self.in_body && (my < BODY_TOP || my > self.body_bottom) {
            return false;
        }
        mx >= r.left && mx < r.right && my >= r.top && my < r.bottom
    }

    fn begin_body(&mut self) {
        self.in_body = true;
        if let Some(dc) = self.dc {
            unsafe { dc.PushAxisAlignedClip(&rect(0.0, BODY_TOP, self.width, self.body_bottom), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        }
    }

    fn end_body(&mut self) {
        if let Some(dc) = self.dc {
            unsafe { dc.PopAxisAlignedClip() };
        }
        self.in_body = false;
    }

    fn set(&self, c: &D2D1_COLOR_F) -> Option<(&ID2D1DeviceContext, &ID2D1SolidColorBrush)> {
        let (dc, b) = (self.dc?, self.brush.as_ref()?);
        unsafe { b.SetColor(c) };
        Some((dc, b))
    }

    fn fill(&self, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
        let r = self.map(r);
        if !self.visible(&r) {
            return;
        }
        if let Some((dc, b)) = self.set(&c) {
            unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, b) };
        }
    }

    fn stroke(&self, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
        let r = self.map(r);
        if !self.visible(&r) {
            return;
        }
        if let Some((dc, b)) = self.set(&c) {
            unsafe { dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, b, 1.0, None) };
        }
    }

    fn circle(&self, cx: f32, cy: f32, radius: f32, c: D2D1_COLOR_F) {
        let m = self.map(rect(cx, cy, cx, cy));
        if !self.visible(&rect(m.left - radius, m.top - radius, m.left + radius, m.top + radius)) {
            return;
        }
        if let Some((dc, b)) = self.set(&c) {
            unsafe {
                dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: m.left, Y: m.top }, radiusX: radius, radiusY: radius }, b);
            }
        }
    }

    fn text(&self, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F) {
        let r = self.map(r);
        if !self.visible(&r) {
            return;
        }
        if let Some((dc, b)) = self.set(&c) {
            let wide: Vec<u16> = s.encode_utf16().collect();
            unsafe { dc.DrawText(&wide, f, &r, b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) };
        }
    }

    /// Height of `s` wrapped to `width`.
    fn wrapped_height(&self, s: &str, f: &IDWriteTextFormat, width: f32) -> f32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(l) = self.dw.CreateTextLayout(&wide, f, width, 1000.0) else { return 30.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = l.GetMetrics(&mut m);
            m.height.ceil()
        }
    }

    /// A format that writes in `family` (empty = the system font), for showing a font's name in itself.
    fn sample(&self, family: &str) -> Option<IDWriteTextFormat> {
        let cache = self.samples?;
        if let Some(f) = cache.borrow().get(family) {
            return Some(f.clone());
        }
        let name: HSTRING = fonts::text_family(family);
        let f = make_fmt(self.dw, PCWSTR(name.as_ptr()), 14.0, DWRITE_FONT_WEIGHT_NORMAL).ok()?;
        cache.borrow_mut().insert(family.to_string(), f.clone());
        Some(f)
    }

    /// Width and baseline (from the top of a `h`-tall box, text centered in it) of `s` drawn with `f`.
    fn measure_text(&self, s: &str, f: &IDWriteTextFormat, h: f32) -> (f32, f32) {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(l) = self.dw.CreateTextLayout(&wide, f, 2000.0, h) else { return (0.0, 0.0) };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = l.GetMetrics(&mut m);
            let mut lm = [DWRITE_LINE_METRICS::default(); 1];
            let mut n = 0u32;
            let base = if l.GetLineMetrics(Some(&mut lm), &mut n).is_ok() && n > 0 { (h - lm[0].height) / 2.0 + lm[0].baseline } else { 0.0 };
            (m.widthIncludingTrailingWhitespace, base)
        }
    }

    /// A value right-aligned in `r`, with its unit ("GHz", "%", "GB") smaller and muted, on the number's baseline.
    fn value(&self, s: &str, r: D2D_RECT_F) {
        self.value_toned(s, r, self.t.text);
    }

    /// [`Painter::value`] with the number in another color (the quieter min and max columns).
    fn value_toned(&self, s: &str, r: D2D_RECT_F, tone: D2D1_COLOR_F) {
        let fm = self.fm;
        let (num, unit) = metrics::split_unit(s);
        let Some((unit, spaced)) = unit else {
            self.text(s, &fm.value, r, tone);
            return;
        };
        let h = r.bottom - r.top;
        let (unit_w, _) = self.measure_text(unit, &fm.unit, h);
        let dy = self.measure_text("0", &fm.value, h).1 - self.measure_text("0", &fm.unit, h).1;
        let gap = if spaced { 2.5 } else { 0.5 };
        self.text(num, &fm.value, D2D_RECT_F { right: r.right - unit_w - gap, ..r }, tone);
        let (a, b) = (tone, self.t.text_secondary);
        let muted = D2D1_COLOR_F { r: a.r + (b.r - a.r) * 0.7, g: a.g + (b.g - a.g) * 0.7, b: a.b + (b.b - a.b) * 0.7, a: a.a + (b.a - a.a) * 0.7 };
        self.text(unit, &fm.unit, D2D_RECT_F { top: r.top + dy, bottom: r.bottom + dy, ..r }, muted);
    }

    /// One entry of the settings navigation column: icon and name, with a pill and fill when it is the open page.
    fn nav_item(&mut self, x: f32, y: f32, tab: Tab, selected: bool) {
        let r = rect(x, y, x + NAV_W, y + NAV_ITEM_H);
        self.hit(r, Action::Tab(tab));
        if selected {
            self.fill(r, 4.0, self.t.hover_fill);
            self.fill(rect(x + 1.0, y + NAV_ITEM_H / 2.0 - 8.0, x + 4.0, y + NAV_ITEM_H / 2.0 + 8.0), 1.5, self.t.accent);
        } else if self.hovered(self.map(r)) {
            self.fill(r, 4.0, self.t.hover_fill);
        }
        let c = self.t.text;
        self.mark(tab.icon(), x + 12.0, y + NAV_ITEM_H / 2.0, c);
        self.text(tab.label(), &self.fm.row_label, rect(x + 40.0, y, x + NAV_W - 6.0, y + NAV_ITEM_H), c);
    }

    fn hit(&mut self, r: D2D_RECT_F, a: Action) {
        let mut m = self.map(r);
        if self.in_body {
            m.top = m.top.max(BODY_TOP);
            m.bottom = m.bottom.min(self.body_bottom);
        }
        if m.bottom > m.top {
            self.hits.push(Hit { r: m, a });
        }
    }

    /// A 16 px icon with its left edge at `x`, centred on `mid`.
    fn mark(&mut self, m: Mark, x: f32, mid: f32, c: D2D1_COLOR_F) {
        match m {
            Mark::Glyph(g) => self.text(g, &self.fm.icon, rect(x - 2.0, mid - 11.0, x + 18.0, mid + 11.0), c),
            Mark::Section(s) => self.icon(s, rect(x, mid - 8.0, x + 16.0, mid + 8.0), c),
        }
    }

    fn icon(&self, s: Section, r: D2D_RECT_F, c: D2D1_COLOR_F) {
        let r = self.map(r);
        if !self.visible(&r) {
            return;
        }
        if let Some((dc, b)) = self.set(&c) {
            super::icons::draw(dc, b, s, r.left, r.top, r.right - r.left);
        }
    }

    /// Width of `s` in `f`, in DIPs.
    fn text_width(&self, s: &str, f: &IDWriteTextFormat) -> f32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(l) = self.dw.CreateTextLayout(&wide, f, 1000.0, 40.0) else { return 40.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = l.GetMetrics(&mut m);
            m.width.ceil()
        }
    }

    /// A horizontal strip of draggable chips. While one is dragged, the others close ranks around a slot at the
    /// spot where it would land, and `drag_target` records that index.
    /// Chips are fitted into `room`: first by tightening them, then by leaving out their icons.
    fn chip_strip(&mut self, x0: f32, y: f32, room: f32, list: ListKind, items: &[(&'static str, &'static str, Option<Section>)]) {
        const GAP: f32 = 6.0;
        let text: Vec<f32> = items.iter().map(|(_, label, _)| self.text_width(label, &self.fm.seg)).collect();
        let used = text.iter().sum::<f32>() + GAP * items.len().saturating_sub(1) as f32;
        let n = items.len() as f32;
        let (icon_pad, icons) = if used + 46.0 * n <= room {
            (46.0, true)
        } else if used + 36.0 * n <= room {
            (36.0, true)
        } else {
            (16.0, false)
        };
        let widths: Vec<f32> = items.iter().zip(&text).map(|((_, _, icon), w)| w + if icon.is_none() { 20.0 } else { icon_pad }).collect();
        let drag = self.drag.filter(|d| d.list == list && d.from < items.len());
        let mut order: Vec<usize> = (0..items.len()).collect();
        if let Some(d) = drag {
            let center = d.x - d.grab + widths[d.from] / 2.0;
            let mut others: Vec<usize> = order.iter().copied().filter(|&i| i != d.from).collect();
            let (mut cx, mut target) = (x0, others.len());
            for (pos, &i) in others.iter().enumerate() {
                if center < cx + widths[i] / 2.0 {
                    target = pos;
                    break;
                }
                cx += widths[i] + GAP;
            }
            others.insert(target, d.from);
            order = others;
            self.drag_target = Some(target);
        }
        let mut x = x0;
        for &i in &order {
            let r = rect(x, y, x + widths[i], y + CHIP_H);
            let (_, label, icon) = items[i];
            if drag.map(|d| d.from) == Some(i) {
                // Empty slot where the dragged chip will land.
                let mut c = self.t.text_secondary;
                c.a *= 0.5;
                self.stroke(r, 6.0, c);
            } else {
                self.hit(r, Action::Chip(list, i));
                let fill = if self.hovered(self.map(r)) && drag.is_none() { self.t.hover_fill } else { self.t.track };
                self.fill(r, 6.0, fill);
                self.chip_content(r, label, icon.filter(|_| icons), self.t.text);
            }
            x += widths[i] + GAP;
        }
        if let Some(d) = drag {
            let end = x - GAP;
            let left = (d.x - d.grab).clamp(x0, (end - widths[d.from]).max(x0));
            let r = rect(left, y - 2.0, left + widths[d.from], y + CHIP_H + 2.0);
            self.fill(r, 6.0, self.t.accent);
            self.chip_content(r, items[d.from].1, items[d.from].2.filter(|_| icons), self.t.on_accent);
        }
    }

    /// A chip's optional icon plus its label.
    fn chip_content(&self, r: D2D_RECT_F, label: &str, icon: Option<Section>, c: D2D1_COLOR_F) {
        match icon {
            Some(sec) => {
                let cy = (r.top + r.bottom) / 2.0;
                self.icon(sec, rect(r.left + 11.0, cy - 8.0, r.left + 27.0, cy + 8.0), c);
                self.text(label, &self.fm.seg, rect(r.left + 28.0, r.top, r.right - 8.0, r.bottom), c);
            }
            None => self.text(label, &self.fm.seg, r, c),
        }
    }

    // ---- controls ----

    fn card(&self, x: f32, y: f32, w: f32, h: f32) {
        let r = rect(x, y, x + w, y + h);
        self.fill(r, CARD_RADIUS, self.t.card_fill);
        self.stroke(r, CARD_RADIUS, self.t.card_stroke);
    }

    fn icon_button(&mut self, x: f32, y: f32, glyph: &str, a: Action) {
        let r = rect(x, y, x + 32.0, y + 32.0);
        self.hit(r, a);
        if self.hovered(self.map(r)) {
            self.fill(r, 4.0, self.t.hover_fill);
        }
        self.text(glyph, &self.fm.icon, r, self.t.text);
    }

    /// Accent push button, right-aligned at `right`.
    fn button(&mut self, right: f32, y: f32, w: f32, label: &str, a: Action) {
        let r = rect(right - w, y, right, y + 28.0);
        self.hit(r, a);
        let mut c = self.t.accent;
        if self.hovered(self.map(r)) {
            c.a = 0.88;
        }
        self.fill(r, 4.0, c);
        self.text(label, &self.fm.seg, r, self.t.on_accent);
    }

    /// WinUI-style toggle switch, 40x20.
    fn toggle(&mut self, x: f32, y: f32, on: bool, a: Action) {
        let r = rect(x, y, x + 40.0, y + 20.0);
        self.hit(rect(x - 2.0, y - 4.0, x + 42.0, y + 24.0), a);
        let hov = self.hovered(self.map(r));
        let cy = y + 10.0;
        if on {
            let mut c = self.t.accent;
            if hov {
                c.a = 0.88;
            }
            self.fill(r, 10.0, c);
            self.circle(x + 30.0, cy, if hov { 7.0 } else { 6.0 }, self.t.on_accent);
        } else {
            if hov {
                self.fill(r, 10.0, self.t.hover_fill);
            }
            self.stroke(rect(x + 0.5, y + 0.5, x + 39.5, y + 19.5), 9.5, self.t.text_secondary);
            self.circle(x + 10.0, cy, if hov { 6.0 } else { 5.0 }, self.t.text_secondary);
        }
    }

    /// An "on" toggle that cannot be changed (the last display that must stay on): dimmed, no hover, not clickable.
    fn toggle_locked(&mut self, x: f32, y: f32) {
        let mut c = self.t.accent;
        c.a = 0.4;
        self.fill(rect(x, y, x + 40.0, y + 20.0), 10.0, c);
        let mut knob = self.t.on_accent;
        knob.a = 0.75;
        self.circle(x + 30.0, y + 10.0, 6.0, knob);
    }

    /// "-  value  +" spin control, right-aligned at `right`. A button is `None` when its limit is reached.
    fn stepper(&mut self, right: f32, y: f32, value: &str, minus: Option<Action>, plus: Option<Action>) {
        const BW: f32 = 28.0;
        const VW: f32 = 40.0;
        let x_plus = right - BW;
        let x_minus = x_plus - VW - BW;
        for (x, glyph, action) in [(x_minus, "\u{2212}", minus), (x_plus, "+", plus)] {
            let r = rect(x, y, x + BW, y + 28.0);
            match action {
                Some(a) => {
                    self.hit(r, a);
                    let fill = if self.hovered(self.map(r)) { self.t.hover_fill } else { self.t.track };
                    self.fill(r, 4.0, fill);
                    self.text(glyph, &self.fm.seg, r, self.t.text);
                }
                None => {
                    self.fill(r, 4.0, self.t.track);
                    let mut dim = self.t.text_secondary;
                    dim.a *= 0.4;
                    self.text(glyph, &self.fm.seg, r, dim);
                }
            }
        }
        self.text(value, &self.fm.value_c, rect(x_minus + BW, y, x_plus, y + 28.0), self.t.text);
    }

    /// Segmented selector, right-aligned at `right`.
    fn segmented(&mut self, right: f32, y: f32, each: f32, opts: &[(&str, bool, Action)]) {
        let x0 = right - each * opts.len() as f32;
        self.fill(rect(x0, y, right, y + 28.0), 6.0, self.t.track);
        for (i, (label, selected, a)) in opts.iter().enumerate() {
            let r = rect(x0 + i as f32 * each + 2.0, y + 2.0, x0 + (i + 1) as f32 * each - 2.0, y + 26.0);
            self.hit(r, *a);
            if *selected {
                self.fill(r, 4.0, self.t.accent);
                self.text(label, &self.fm.seg, r, self.t.on_accent);
            } else {
                if self.hovered(self.map(r)) {
                    self.fill(r, 4.0, self.t.hover_fill);
                }
                self.text(label, &self.fm.seg, r, self.t.text);
            }
        }
    }
}

/// Opens a folder or web address with whatever Windows has registered for it. It goes through Explorer, which hands it
/// to the running desktop, so a browser doesn't start with this app's administrator rights.
fn open_with_shell(target: &str) {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let _ = std::process::Command::new(std::path::PathBuf::from(windows).join("explorer.exe")).arg(target).spawn();
}

fn header(p: &mut Painter, page: Page, title: &str, subtitle: &str) {
    let fm = p.fm;
    match page {
        Page::Dashboard => {
            p.text("System", &fm.title, rect(PAD + 6.0, PAD, p.width - PAD - 40.0, PAD + HEADER_H), p.t.text);
            p.icon_button(p.width - PAD - 36.0, PAD + 4.0, "\u{E713}", Action::OpenSettings);
        }
        Page::Settings => {
            p.icon_button(PAD + 2.0, PAD + 4.0, "\u{E72B}", Action::Back);
            p.text("Settings", &fm.title, rect(PAD + 44.0, PAD, CONTENT_X, PAD + HEADER_H), p.t.text);
            p.text(title, &fm.title, rect(CONTENT_X + 2.0, PAD, p.width - PAD, PAD + HEADER_H), p.t.text);
            let left = CONTENT_X + p.text_width(title, &fm.title) + 16.0;
            p.text(subtitle, &fm.subtitle, rect(left, PAD + 2.0, p.width - PAD - 2.0, PAD + HEADER_H + 2.0), p.t.text_secondary);
        }
    }
}

fn card_height(c: &Card) -> f32 {
    let rows: f32 = c.rows.iter().map(|r| ROW_H + if r.frac.is_some() { BAR_EXTRA } else { 0.0 }).sum();
    let note = if c.note.is_some() { NOTE_H + 4.0 } else { 0.0 };
    let columns = if c.reset.is_some() { COLS_H } else { 0.0 };
    10.0 + CARD_TITLE_H + 2.0 + columns + rows + note + 10.0
}

/// Dashboard page body. Returns the content height.
fn dashboard_body(p: &mut Painter, cards: &[Card]) -> f32 {
    let fm = p.fm;
    let mut y = 0.0;
    for c in cards {
        let h = card_height(c);
        p.card(PAD, y, p.width - 2.0 * PAD, h);
        let (x0, x1) = (PAD + CARD_PAD, p.width - PAD - CARD_PAD);
        let ty = y + 10.0;
        p.icon(c.section, rect(x0, ty + 4.0, x0 + 16.0, ty + 20.0), p.t.text);
        let title_w = p.text_width(&c.title, &fm.card_title);
        p.text(&c.title, &fm.card_title, rect(x0 + 24.0, ty, x0 + 26.0 + title_w, ty + CARD_TITLE_H), p.t.text);
        if !c.subtitle.is_empty() {
            p.text(&c.subtitle, &fm.subtitle, rect(x0 + 36.0 + title_w, ty, x1, ty + CARD_TITLE_H), p.t.text_secondary);
        }
        let mut ry = ty + CARD_TITLE_H + 2.0;
        // Right edges of the current, min and max columns.
        let cols = [x1 - 2.0 * VAL_COL_W, x1 - VAL_COL_W, x1];
        if let Some(device) = c.reset {
            let button = rect(x0, ry, x0 + 60.0, ry + COLS_H - 2.0);
            p.hit(button, Action::ResetRanges(device));
            p.fill(button, 4.0, p.t.track);
            if p.hovered(p.map(button)) {
                p.fill(button, 4.0, p.t.hover_fill);
            }
            p.text("\u{21BA} Reset", &fm.seg, button, p.t.text);
            for (right, title) in cols.iter().zip(["Current", "Min", "Max"]) {
                p.text(title, &fm.unit, rect(right - VAL_COL_W, ry, *right, ry + COLS_H - 2.0), p.t.text_secondary);
            }
            ry += COLS_H;
        }
        for r in &c.rows {
            match &r.range {
                Some((min, max)) => {
                    p.text(&r.label, &fm.row_label, rect(x0, ry, cols[0] - VAL_COL_W + 8.0, ry + ROW_H), p.t.text_secondary);
                    p.value(&r.value, rect(cols[0] - VAL_COL_W, ry, cols[0], ry + ROW_H));
                    p.value_toned(min, rect(cols[1] - VAL_COL_W, ry, cols[1], ry + ROW_H), p.t.text_secondary);
                    p.value_toned(max, rect(cols[2] - VAL_COL_W, ry, cols[2], ry + ROW_H), p.t.text_secondary);
                }
                None => {
                    p.text(&r.label, &fm.row_label, rect(x0, ry, x1 - 92.0, ry + ROW_H), p.t.text_secondary);
                    p.value(&r.value, rect(x0 + 100.0, ry, x1, ry + ROW_H));
                }
            }
            ry += ROW_H;
            if let Some(f) = r.frac {
                p.fill(rect(x0, ry, x1, ry + 4.0), 2.0, p.t.track);
                if f > 0.0 {
                    p.fill(rect(x0, ry, x0 + ((x1 - x0) * f).max(4.0), ry + 4.0), 2.0, if r.hot { p.t.bad } else { p.t.accent });
                }
                ry += BAR_EXTRA;
            }
        }
        if let Some(n) = c.note {
            let r = rect(x0, ry + 2.0, x1, ry + 2.0 + NOTE_H);
            p.hit(
                r,
                match c.section {
                    Section::Cpu => Action::OpenTab(Tab::Cpu),
                    Section::Claude => Action::OpenTab(Tab::Claude),
                    _ => Action::OpenSettings,
                },
            );
            if p.hovered(p.map(r)) {
                p.fill(r, 4.0, p.t.hover_fill);
            }
            p.text(n, &fm.note, r, p.t.text_secondary);
        }
        y += h + CARD_GAP;
    }
    if cards.is_empty() {
        p.text(
            "No metrics are enabled. Open settings to choose some.",
            &fm.label,
            rect(PAD + 6.0, 0.0, p.width - PAD, 40.0),
            p.t.text_secondary,
        );
        y = 40.0 + CARD_GAP;
    }
    y - CARD_GAP + PAD
}

/// Things the settings page needs besides the config.
/// A graphics card as the settings page needs it.
struct GpuInfo {
    name: String,
    hidden_in_flyout: bool,
    on_taskbar: bool,
}

/// A network adapter as the settings page needs it.
struct AdapterInfo {
    name: String,
    connected: bool,
    included: bool,
}

/// A display as the settings page needs it.
struct DisplayInfo {
    label: String,
    on: bool,
}

struct View {
    claude: ClaudeStats,
    claude_msg: Option<String>,
    cpu_name: String,
    ram_total: Option<u64>,
    gpus: Vec<GpuInfo>,
    displays: Vec<DisplayInfo>,
    all_displays: bool,
    /// The display the widget moves to during fullscreen apps (index into `displays`), None = any free one.
    fullscreen_display: Option<usize>,
    /// Some display besides the main one has a taskbar ("Show my taskbar on all displays" is on).
    other_taskbars: bool,
    adapters: Vec<AdapterInfo>,
    disks: Vec<DiskStats>,
    autostart: bool,
    autostart_msg: Option<String>,
    pawn: Option<Unavailable>,
    setup: SetupState,
    pawn_msg: Option<String>,
    query: String,
    caret: bool,
    fonts: Rc<Vec<String>>,
}

impl Fly {
    fn view(&self) -> View {
        let cfg = config::get();
        let on_taskbar: Vec<&str> = metrics::taskbar_gpus(&cfg, &self.snap).iter().map(|g| g.key.as_str()).collect();
        let gpus = self
            .snap
            .gpus
            .iter()
            .map(|g| GpuInfo { name: g.name.clone(), hidden_in_flyout: cfg.gpus_hidden.contains(&g.key), on_taskbar: on_taskbar.contains(&g.key.as_str()) })
            .collect();
        let counted: Vec<&str> = self.snap.net.included(&cfg.net_adapters).map(|a| a.name.as_str()).collect();
        let adapters = self
            .snap
            .net
            .adapters
            .iter()
            .map(|a| AdapterInfo { name: a.name.clone(), connected: a.connected, included: counted.contains(&a.name.as_str()) })
            .collect();
        let all = displays::list();
        let chosen = displays::selected(&cfg.widget_displays, &all);
        let display_rows = all.iter().map(|d| DisplayInfo { label: d.label.clone(), on: chosen.iter().any(|c| c.key == d.key) }).collect();
        let mut claude = self.snap.claude.clone();
        if let Some(l) = self.claude_link {
            claude.link = l;
        }
        let mut v = View {
            claude,
            claude_msg: self.claude_msg.clone(),
            cpu_name: self.cpu_name.clone(),
            ram_total: self.snap.ram.map(|r| r.total_bytes),
            gpus,
            displays: display_rows,
            all_displays: cfg.widget_displays.iter().any(|k| k == displays::ALL),
            fullscreen_display: all.iter().position(|d| d.key == cfg.fullscreen_display),
            other_taskbars: displays::trays().len() >= 2,
            adapters,
            disks: self.snap.disks.clone(),
            autostart: self.autostart,
            autostart_msg: self.autostart_msg.clone(),
            pawn: self.snap.pawn,
            setup: setup::state(),
            pawn_msg: self.pawn_msg.clone(),
            query: self.query.clone(),
            caret: self.caret,
            fonts: self.fonts.clone(),
        };
        // Developer preview of the driver card's states for screenshots: HWM_FAKE_PAWN=active|missing|restart|failed.
        if let Ok(f) = std::env::var("HWM_FAKE_PAWN") {
            match f.as_str() {
                "active" => v.pawn = None,
                "missing" => v.pawn = Some(Unavailable::NotInstalled),
                "restart" => {
                    v.pawn = Some(Unavailable::NotInstalled);
                    v.setup = SetupState::Done { reboot: true };
                }
                "failed" => {
                    v.pawn = Some(Unavailable::NotInstalled);
                    v.setup = SetupState::Failed("Download failed. Check your internet connection.".into());
                }
                _ => {}
            }
        }
        v
    }

    /// Window position for the slide-in: ease-out cubic from SLIDE DIPs below the resting place.
    fn apply_pos(&self) {
        let t = (self.opened.elapsed().as_secs_f32() / ANIM.as_secs_f32()).min(1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        let offset = ((1.0 - eased) * SLIDE * self.scale) as i32;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                self.x,
                self.final_y + offset,
                self.surface.width as i32,
                self.surface.height as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    /// (the height the window wants to be able to show, the height there is to scroll through), both below the header.
    fn heights(&self, cfg: &Config, cards: &[Card], view: &View) -> (f32, f32) {
        let mut p = Painter::new(None, self.theme, &self.fmts, &self.dwrite, self.drag, None, 0.0, f32::MAX, page_width(self.page));
        p.in_body = true;
        match self.page {
            Page::Dashboard => {
                let h = dashboard_body(&mut p, cards);
                (h, h)
            }
            Page::Settings => {
                let fit = settings::target(&p, cfg, view) + PAD;
                let shown = if self.picking { settings::font_list(&mut p, cfg, view) } else { settings::page(&mut p, cfg, view, self.tab) };
                // Every page keeps the same height; only the list of fonts is longer than the window.
                (fit, fit.max(shown + PAD))
            }
        }
    }

    /// Re-measures the page, resizes the window to fit (scrolling when it can't), and redraws.
    fn render(&mut self) {
        let cfg = config::get();
        if cfg.font != self.font {
            if let Ok(fm) = make_fmts(&self.dwrite, &cfg.font) {
                self.fmts = fm;
                self.font = cfg.font.clone();
            }
        }
        let cards = metrics::flyout_cards(&cfg, &self.snap, &self.cpu_name, &ranges::current());
        let view = self.view();
        let (fit, content_h) = self.heights(&cfg, &cards, &view);
        let win_h = (BODY_TOP + fit).min(self.max_h_dip);
        let body_bottom = win_h;
        self.max_scroll = (BODY_TOP + content_h - win_h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, self.max_scroll);

        let win_w = page_width(self.page);
        let (w_px, h_px) = ((win_w * self.scale).ceil() as u32, (win_h * self.scale).ceil() as u32);
        if h_px != self.surface.height || w_px != self.surface.width {
            let _ = self.surface.resize(w_px, h_px);
            self.final_y = self.taskbar_top - h_px as i32 - (GAP_ABOVE_TASKBAR * self.scale) as i32;
            self.apply_pos();
        }

        let (t, fm, mouse, scroll, page, max_scroll, tab, picking) = (self.theme, &self.fmts, self.mouse, self.scroll, self.page, self.max_scroll, self.tab, self.picking);
        let (dw, drag, samples) = (&self.dwrite, self.drag, &self.samples);
        let (title, subtitle) = if picking { ("Font", String::new()) } else { (tab.label(), settings::subtitle(&view, tab)) };
        let mut hits = Vec::new();
        let mut drag_target = None;
        let _ = self.surface.frame(|dc| {
            let mut p = Painter::new(Some(dc), t, fm, dw, drag, mouse, scroll, body_bottom, win_w);
            p.samples = Some(samples);
            header(&mut p, page, title, &subtitle);
            if page == Page::Settings {
                settings::nav(&mut p, tab, BODY_TOP); // stays put while the page beside it scrolls
            }
            p.begin_body();
            match page {
                Page::Dashboard => {
                    dashboard_body(&mut p, &cards);
                }
                Page::Settings if picking => {
                    settings::font_list(&mut p, &cfg, &view);
                }
                Page::Settings => {
                    settings::page(&mut p, &cfg, &view, tab);
                }
            }
            p.end_body();
            if max_scroll > 0.0 {
                // Slim scroll indicator.
                let track = body_bottom - BODY_TOP - 8.0;
                let thumb = (track * track / (track + max_scroll)).max(24.0);
                let top = BODY_TOP + 4.0 + (track - thumb) * (scroll / max_scroll);
                let mut c = t.text_secondary;
                c.a *= 0.5;
                p.in_body = false;
                p.fill(rect(win_w - 5.0, top, win_w - 2.0, top + thumb), 1.5, c);
            }
            drag_target = p.drag_target;
            hits = p.hits;
        });
        self.hits = hits;
        self.drag_target = drag_target;
    }

    /// Shows the search box's cursor and starts its blink over, at the speed Windows is set to (which may be not at all).
    fn show_caret(&mut self) {
        self.caret = true;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CARET);
            let blink = GetCaretBlinkTime();
            if blink != 0 && blink != u32::MAX {
                SetTimer(Some(self.hwnd), TIMER_CARET, blink, None);
            }
        }
    }

    fn hit_at(&self, x: f32, y: f32) -> Option<Action> {
        self.hit_full(x, y).map(|(a, _)| a)
    }

    fn hit_full(&self, x: f32, y: f32) -> Option<(Action, D2D_RECT_F)> {
        self.hits.iter().rev().find(|h| x >= h.r.left && x < h.r.right && y >= h.r.top && y < h.r.bottom).map(|h| (h.a, h.r))
    }

    /// Mouse-down on a chip starts a drag; the mouse is captured so it keeps tracking outside the window.
    fn begin_drag(&mut self, hwnd: HWND, x: f32, y: f32) {
        if let Some((Action::Chip(list, from), r)) = self.hit_full(x, y) {
            self.drag = Some(Drag { list, from, grab: x - r.left, x });
            self.drag_target = None;
            unsafe {
                SetCapture(hwnd);
            }
            self.render();
        }
    }

    /// Mouse-up while dragging: commit the new order, save it, and tell the widget.
    fn end_drag(&mut self) {
        let Some(d) = self.drag.take() else { return };
        unsafe {
            let _ = ReleaseCapture();
        }
        if let Some(to) = self.drag_target.take() {
            if to != d.from {
                let mut cfg = config::get();
                match d.list {
                    ListKind::Rows => {
                        let visible: Vec<String> = shown_rows(&cfg).iter().map(|s| s.key().to_string()).collect();
                        cfg.row_order = reorder_visible(&cfg.row_order, &visible, d.from, to);
                    }
                    ListKind::Cols => {
                        let visible: Vec<String> = metrics::visible_kinds(&cfg).iter().map(|k| k.key().to_string()).collect();
                        cfg.col_order = reorder_visible(&cfg.col_order, &visible, d.from, to);
                    }
                }
                config::set(cfg);
                unsafe {
                    let _ = PostMessageW(Some(self.widget), WM_CONFIG, WPARAM(0), LPARAM(0));
                }
            }
        }
        self.render();
    }

    fn apply(&mut self, a: Action) {
        let mut cfg = config::get();
        match a {
            Action::Chip(..) => {}
            Action::ResetRanges(device) => {
                let name = match device {
                    Device::Cpu => Some(ranges::CPU.to_string()),
                    Device::Gpu(i) => self.snap.gpus.get(i).map(|g| ranges::gpu_device(&g.key)),
                };
                if let Some(name) = name {
                    ranges::restart(&name, &self.snap);
                }
            }
            Action::Labels(l) => cfg.label_style = l.to_string(),
            Action::Badge(b) => cfg.label_badge = b,
            Action::CpuGpuBars(b) => cfg.cpu_gpu_bars = b,
            Action::DiskStyle(st) => cfg.disk_style = st.to_string(),
            Action::DiskLayout(l) => cfg.disk_layout = l.to_string(),
            Action::NetUnit(u) => cfg.net_unit = u.to_string(),
            Action::NetLayout(l) => cfg.net_layout = l.to_string(),
            Action::NetAdapter(i) => {
                if let Some(name) = self.snap.net.adapters.get(i).map(|a| a.name.clone()) {
                    // Start from what is counted now (no choice yet = every adapter), then flip this one.
                    let mut sel: Vec<String> = self.snap.net.included(&cfg.net_adapters).map(|a| a.name.clone()).collect();
                    match sel.iter().position(|n| *n == name) {
                        // At least one adapter always counts.
                        Some(pos) if sel.len() > 1 => {
                            sel.remove(pos);
                        }
                        Some(_) => {}
                        None => sel.push(name),
                    }
                    // Every adapter on again is "all", which also picks up adapters plugged in later.
                    cfg.net_adapters = if sel.len() == self.snap.net.adapters.len() { Vec::new() } else { sel };
                }
            }
            Action::GpuToggle(i, target) => {
                if let Some(key) = self.snap.gpus.get(i).map(|g| g.key.clone()) {
                    match target {
                        Target::Flyout => match cfg.gpus_hidden.iter().position(|k| *k == key) {
                            Some(pos) => {
                                cfg.gpus_hidden.remove(pos);
                            }
                            None => cfg.gpus_hidden.push(key),
                        },
                        Target::Pinned => {
                            // Start from what the taskbar effectively shows now (no choice yet = the first card).
                            let mut sel: Vec<String> = metrics::taskbar_gpus(&cfg, &self.snap).iter().map(|g| g.key.clone()).collect();
                            match sel.iter().position(|k| *k == key) {
                                // The taskbar always shows at least one card.
                                Some(pos) if sel.len() > 1 => {
                                    sel.remove(pos);
                                }
                                Some(_) => {}
                                None => sel.push(key),
                            }
                            cfg.gpus_pinned = sel;
                        }
                    }
                }
            }
            Action::DiskToggle(i, target) => {
                if let Some(d) = self.snap.disks.get(i) {
                    let root = d.root.clone();
                    let list = match target {
                        Target::Flyout => &mut cfg.disks_hidden,
                        Target::Pinned => &mut cfg.disks_pinned,
                    };
                    match list.iter().position(|r| *r == root) {
                        Some(pos) => {
                            list.remove(pos);
                        }
                        None => list.push(root),
                    }
                }
            }
            Action::FontStep(d) => cfg.font_size = (cfg.font_size + d as f32).clamp(9.0, 15.0),
            Action::GapStep(d) => cfg.gap = (cfg.gap + d as f32).clamp(2.0, 24.0),
            Action::OpenSettings => {
                self.page = Page::Settings;
                self.scroll = 0.0;
            }
            Action::Back => {
                // From the list of fonts, back to the page it was opened from.
                if self.picking {
                    self.picking = false;
                } else {
                    self.page = Page::Dashboard;
                }
                self.scroll = 0.0;
            }
            Action::Tab(t) => {
                self.tab = t;
                self.picking = false;
                self.scroll = 0.0;
            }
            Action::PickFont => {
                if self.fonts.is_empty() {
                    self.fonts = Rc::new(fonts::installed(&self.dwrite));
                }
                self.picking = true;
                self.query.clear();
                self.scroll = 0.0;
                self.show_caret();
            }
            Action::SetFont(i) => {
                cfg.font = match i.checked_sub(1) {
                    Some(n) => self.fonts.get(n).cloned().unwrap_or_default(),
                    None => String::new(),
                };
            }
            Action::OpenTab(t) => {
                self.page = Page::Settings;
                self.tab = t;
                self.scroll = 0.0;
            }
            Action::ClaudePoll(m) => cfg.claude_poll_minutes = m,
            Action::ClaudeConnect => match claude_setup::connect() {
                Ok(()) => {
                    self.claude_msg = None;
                    self.claude_link = Some(Link::Connected);
                }
                Err(e) => self.claude_msg = Some(e),
            },
            Action::ClaudeDisconnect => match claude_setup::disconnect() {
                Ok(()) => {
                    self.claude_msg = None;
                    self.claude_link = Some(Link::NotConnected);
                }
                Err(e) => self.claude_msg = Some(e),
            },
            Action::DisplayAll(on) => {
                cfg.widget_displays = if on {
                    vec![displays::ALL.to_string()]
                } else {
                    displays::selected(&cfg.widget_displays, &displays::list()).iter().map(|d| d.key.clone()).collect()
                };
            }
            Action::DisplayToggle(i) => {
                let all = displays::list();
                if let Some(key) = all.get(i).map(|d| d.key.clone()) {
                    // Start from where the widget shows now, then flip this display; at least one always stays on.
                    let mut sel: Vec<String> = displays::selected(&cfg.widget_displays, &all).iter().map(|d| d.key.clone()).collect();
                    match sel.iter().position(|k| *k == key) {
                        Some(pos) if sel.len() > 1 => {
                            sel.remove(pos);
                        }
                        Some(_) => {}
                        None => sel.push(key),
                    }
                    // Every display on again is "all", which also covers displays plugged in later.
                    cfg.widget_displays = if sel.len() == all.len() { vec![displays::ALL.to_string()] } else { sel };
                }
            }
            Action::FullscreenMove(on) => cfg.fullscreen_move = on,
            Action::FullscreenDisplay(i) => {
                cfg.fullscreen_display = i.and_then(|i| displays::list().get(i).map(|d| d.key.clone())).unwrap_or_default();
            }
            Action::OpenFolder => {
                if let Some(appdata) = std::env::var_os("APPDATA") {
                    open_with_shell(&std::path::PathBuf::from(appdata).join("TaskbarHWM").to_string_lossy());
                }
            }
            Action::OpenUrl => open_with_shell("https://github.com/joeabouserhal/TaskbarHWM"),
            Action::Toggle(id, target) => {
                let list = match target {
                    Target::Flyout => &mut cfg.flyout,
                    Target::Pinned => &mut cfg.pinned,
                };
                if let Some(i) = list.iter().position(|x| x == id) {
                    list.remove(i);
                } else {
                    list.push(id.to_string());
                    list.sort_by_key(|x| metrics::order(x));
                }
            }
            Action::Autostart(on) => {
                if !self.elevated {
                    self.autostart_msg = Some("Run TaskbarHWM as administrator to change this.".into());
                } else {
                    let r = if on { autostart::enable() } else { autostart::disable() };
                    self.autostart_msg = r.err();
                    self.autostart = autostart::is_enabled();
                }
            }
            Action::InstallPawn => {
                if !self.elevated {
                    self.pawn_msg = Some("Run TaskbarHWM as administrator to install the driver.".into());
                } else {
                    self.pawn_msg = None;
                    setup::start_install(self.widget.0 as isize);
                }
            }
            Action::Fahrenheit(f) => cfg.fahrenheit = f,
            Action::Interval(ms) => cfg.interval_ms = ms,
            Action::Tint(t) => {
                cfg.tint = t;
                super::backdrop::apply(self.hwnd, self.theme.dark, t);
            }
        }
        if !matches!(a, Action::Chip(..) | Action::PickFont | Action::OpenSettings | Action::Back | Action::Tab(_) | Action::OpenTab(_) | Action::ClaudeConnect | Action::ClaudeDisconnect | Action::OpenFolder | Action::OpenUrl | Action::Autostart(_) | Action::InstallPawn | Action::ResetRanges(_)) {
            config::set(cfg);
            unsafe {
                let _ = PostMessageW(Some(self.widget), WM_CONFIG, WPARAM(0), LPARAM(0));
            }
        }
        self.render();
    }
}

/// The taskbar widget's rows that are on the taskbar, in their order.
fn shown_rows(cfg: &Config) -> Vec<Section> {
    cfg.row_order.iter().filter_map(|k| Section::from_key(k)).filter(|&s| metrics::section_pinned(cfg, s)).collect()
}

/// Moves one of the `visible` entries from index `from` to index `to` (among the visible ones), leaving entries
/// that aren't shown where they are in `full`.
fn reorder_visible(full: &[String], visible: &[String], from: usize, to: usize) -> Vec<String> {
    let mut moved = visible.to_vec();
    if from >= moved.len() {
        return full.to_vec();
    }
    let item = moved.remove(from);
    moved.insert(to.min(moved.len()), item);
    let mut it = moved.into_iter();
    full.iter().map(|k| if visible.contains(k) { it.next().unwrap_or_else(|| k.clone()) } else { k.clone() }).collect()
}

fn anim_tick() {
    FLY.with(|cell| {
        let Ok(guard) = cell.try_borrow() else { return };
        if let Some(f) = guard.as_ref() {
            f.apply_pos();
            if f.opened.elapsed() >= ANIM {
                unsafe {
                    let _ = KillTimer(Some(f.hwnd), TIMER_ANIM);
                }
            }
        }
    });
}

fn client_dip(lp: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    (x / scale, y / scale)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            // HWM_KEEP_OPEN is a developer switch for automated screenshots; users never set it.
            if std::env::var_os("HWM_KEEP_OPEN").is_none() {
                close(true);
            }
            return LRESULT(0);
        }
        // Alt+F4: close it properly, not just the window out from under the state.
        WM_CLOSE => {
            close(false);
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => {
            // Escape steps out of the list of fonts first.
            let mut listed = false;
            with_fly(|f| {
                if f.picking {
                    listed = true;
                    f.apply(Action::Back);
                }
            });
            if !listed {
                close(false);
            }
            return LRESULT(0);
        }
        // Typing narrows the list of fonts.
        WM_CHAR => {
            with_fly(|f| {
                if !f.picking {
                    return;
                }
                match char::from_u32(wp.0 as u32) {
                    Some('\u{8}') => {
                        f.query.pop();
                    }
                    Some(c) if !c.is_control() && f.query.chars().count() < 40 => f.query.push(c),
                    _ => return,
                }
                f.scroll = 0.0;
                f.show_caret(); // stays solid while typing
                f.render();
            });
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == TIMER_CARET => {
            with_fly(|f| {
                if f.picking {
                    f.caret = !f.caret;
                    f.render();
                } else {
                    let _ = KillTimer(Some(f.hwnd), TIMER_CARET);
                }
            });
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            anim_tick();
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            with_fly(|f| {
                let m = client_dip(lp, f.scale);
                f.mouse = Some(m);
                if let Some(d) = f.drag.as_mut() {
                    d.x = m.0;
                }
                if !f.tracking {
                    f.tracking = true;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                f.render();
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with_fly(|f| {
                f.mouse = None;
                f.tracking = false;
                f.render();
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            with_fly(|f| {
                let (x, y) = client_dip(lp, f.scale);
                f.begin_drag(hwnd, x, y);
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            with_fly(|f| {
                if f.drag.is_some() {
                    // The release position is authoritative: repaint at it so the drop target matches.
                    let (x, _) = client_dip(lp, f.scale);
                    if let Some(d) = f.drag.as_mut() {
                        d.x = x;
                    }
                    f.render();
                    f.end_drag();
                    return;
                }
                let (x, y) = client_dip(lp, f.scale);
                if let Some(a) = f.hit_at(x, y) {
                    f.apply(a);
                }
            });
            return LRESULT(0);
        }
        // Lost the mouse capture some other way (e.g. Alt+Tab): abandon the drag.
        WM_CAPTURECHANGED => {
            with_fly(|f| {
                if f.drag.take().is_some() {
                    f.drag_target = None;
                    f.render();
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            with_fly(|f| {
                if f.max_scroll > 0.0 {
                    f.scroll = (f.scroll - delta * WHEEL_STEP).clamp(0.0, f.max_scroll);
                    f.render();
                }
            });
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
