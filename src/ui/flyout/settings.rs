//! The settings pages. A navigation column on the left and one wide column beside it: a heading over each group of
//! settings, one row per setting (name, a line about it, and its control at the right end), and a table of switches
//! wherever the same choice is made for several things (which readings to show, which disks).
use super::*;
use crate::ui::fonts;

/// Width of the column the pages are laid out in.
pub(super) const CONTENT_W: f32 = 456.0;
const X0: f32 = CONTENT_X;
const X1: f32 = CONTENT_X + CONTENT_W;
const INSET: f32 = 14.0;
/// Space between the rows of one group, and between one group and the next.
const GAP: f32 = 4.0;
const GROUP_GAP: f32 = 12.0;
const GROUP_H: f32 = 22.0;
/// A setting row with only a name, and with a line about it too.
const ONE_LINE_H: f32 = 44.0;
const TWO_LINE_H: f32 = 54.0;
/// A table's heading and each of its lines.
const HEAD_H: f32 = 30.0;
const LINE_H: f32 = 34.0;
/// Left edges of the two columns of switches in a table.
const COL_B: f32 = X1 - INSET - 46.0;
const COL_A: f32 = COL_B - 68.0;
const FONT_ROW_H: f32 = 32.0;
const SEARCH_H: f32 = 38.0;

/// A chip to drag: its key, its label, and the section whose icon it carries.
type Chip = (&'static str, &'static str, Option<Section>);

/// One switch in a table: whether it is on, and what clicking it does (nothing = locked on).
type Switch = Option<(bool, Option<Action>)>;

/// The navigation column, starting at `top`. Returns its height.
pub(super) fn nav(p: &mut Painter, tab: Tab, top: f32) -> f32 {
    let fm = p.fm;
    let x = PAD;
    let mut y = top;
    for t in [Tab::General, Tab::Appearance, Tab::Widget] {
        p.nav_item(x, y, t, t == tab);
        y += NAV_ITEM_H + 2.0;
    }
    y += 6.0;
    p.text("Readings", &fm.row_label, rect(x + 12.0, y, x + NAV_W, y + 22.0), p.t.text_secondary);
    y += 24.0;
    for t in Tab::METRICS {
        p.nav_item(x, y, t, t == tab);
        y += NAV_ITEM_H + 2.0;
    }
    y += 6.0;
    p.fill(rect(x + 8.0, y, x + NAV_W - 8.0, y + 1.0), 0.0, p.t.track);
    y += 7.0;
    p.nav_item(x, y, Tab::About, tab == Tab::About);
    y + NAV_ITEM_H - top
}

/// The name of the hardware a page is about, shown beside the page's title.
pub(super) fn subtitle(view: &View, tab: Tab) -> String {
    match tab {
        Tab::Cpu => view.cpu_name.clone(),
        // With several cards, the page lists them.
        Tab::Gpu => match view.gpus.as_slice() {
            [one] => one.name.clone(),
            _ => String::new(),
        },
        Tab::Memory => view.ram_total.map(|b| format!("{:.1} GB total", b as f64 / (1024.0 * 1024.0 * 1024.0))).unwrap_or_default(),
        Tab::Network => {
            let up: Vec<&str> = view.adapters.iter().filter(|a| a.connected).map(|a| a.name.as_str()).collect();
            if view.adapters.is_empty() {
                String::new()
            } else if up.is_empty() {
                "Not connected".to_string()
            } else {
                up.join(", ")
            }
        }
        _ => String::new(),
    }
}

/// The height every settings page is given: the tallest page (or the navigation column), so the window never changes
/// size when you move between pages.
pub(super) fn target(p: &Painter, cfg: &Config, view: &View) -> f32 {
    let mut m = dry_painter(p);
    let mut tallest = nav(&mut m, Tab::General, 0.0);
    for tab in Tab::ALL {
        tallest = tallest.max(page(&mut dry_painter(p), cfg, view, tab));
    }
    tallest
}

/// A painter that measures without drawing, with the same fonts and width as `p`.
fn dry_painter<'a>(p: &Painter<'a>) -> Painter<'a> {
    let mut m = Painter::new(None, p.t, p.fm, p.dw, None, None, 0.0, f32::MAX, p.width);
    m.in_body = true;
    m
}

/// Draws one settings page and returns its height.
pub(super) fn page(p: &mut Painter, cfg: &Config, view: &View, tab: Tab) -> f32 {
    let mut y = 0.0;
    let y = &mut y;
    match tab {
        Tab::General => general(p, y, cfg, view),
        Tab::Appearance => appearance(p, y, cfg),
        Tab::Widget => widget(p, y, cfg),
        Tab::Cpu => {
            readings(p, y, Section::Cpu, cfg);
            pawn(p, y, view);
        }
        Tab::Gpu => gpu(p, y, cfg, view),
        Tab::Memory => readings(p, y, Section::Ram, cfg),
        Tab::Disks => disks(p, y, cfg, view),
        Tab::Network => network(p, y, cfg, view),
        Tab::Claude => claude(p, y, cfg, view),
        Tab::About => about(p, y),
    }
    (*y - GAP).max(0.0)
}

// ---- building blocks ----

/// The heading over a group of settings: its icon, on a badge like the widget's labels have, and its name.
fn group(p: &mut Painter, y: &mut f32, icon: Mark, name: &str) {
    let fm = p.fm;
    if *y > 0.0 {
        *y += GROUP_GAP - GAP;
    }
    p.fill(rect(X0, *y, X0 + GROUP_H, *y + GROUP_H), 4.0, p.t.badge_fill);
    p.mark(icon, X0 + (GROUP_H - 16.0) / 2.0, *y + GROUP_H / 2.0, p.t.text);
    p.text(name, &fm.group, rect(X0 + GROUP_H + 8.0, *y, X1, *y + GROUP_H), p.t.text);
    *y += GROUP_H + GAP;
}

/// One setting's card: its name, an optional line about it, and room for a control `control_w` wide at the right end.
/// Returns the control's right edge and vertical middle.
fn setting(p: &mut Painter, y: &mut f32, title: &str, about: &str, control_w: f32) -> (f32, f32) {
    let fm = p.fm;
    let h = if about.is_empty() { ONE_LINE_H } else { TWO_LINE_H };
    let top = *y;
    p.card(X0, top, CONTENT_W, h);
    let text_r = X1 - INSET - control_w - 12.0;
    if about.is_empty() {
        p.text(title, &fm.row_title, rect(X0 + INSET, top, text_r, top + h), p.t.text);
    } else {
        p.text(title, &fm.row_title, rect(X0 + INSET, top + 8.0, text_r, top + 28.0), p.t.text);
        p.text(about, &fm.desc, rect(X0 + INSET, top + 28.0, text_r, top + 46.0), p.t.text_secondary);
    }
    *y += h + GAP;
    (X1 - INSET, top + h / 2.0)
}

/// A setting that is on or off.
fn switch(p: &mut Painter, y: &mut f32, title: &str, about: &str, on: bool, a: Action) {
    let (right, mid) = setting(p, y, title, about, 40.0);
    p.toggle(right - 40.0, mid - 10.0, on, a);
}

/// A setting picked from a few values, each segment as wide as the longest label needs.
fn choice(p: &mut Painter, y: &mut f32, title: &str, about: &str, options: &[(&str, bool, Action)]) {
    let fm = p.fm;
    let each = options.iter().map(|(label, ..)| p.text_width(label, &fm.seg)).fold(20.0, f32::max) + 22.0;
    let (right, mid) = setting(p, y, title, about, each * options.len() as f32);
    p.segmented(right, mid - 14.0, each, options);
}

/// A line of secondary text under a card, wrapped to the column.
fn note(p: &mut Painter, y: &mut f32, text: &str) {
    let fm = p.fm;
    let h = p.wrapped_height(text, &fm.note, CONTENT_W - 2.0 * INSET);
    p.text(text, &fm.note, rect(X0 + INSET, *y + 2.0, X1 - INSET, *y + 2.0 + h), p.t.text_secondary);
    *y += h + 2.0 + GAP;
}

/// A card listing several things with a column of switches or two: `heads` names the columns (an empty name = no
/// column on that side).
fn table(p: &mut Painter, y: &mut f32, first: &str, heads: [&str; 2], lines: &[(String, [Switch; 2])]) {
    let fm = p.fm;
    let h = HEAD_H + lines.len() as f32 * LINE_H + 4.0;
    p.card(X0, *y, CONTENT_W, h);
    p.text(first, &fm.desc, rect(X0 + INSET, *y, COL_A - 10.0, *y + HEAD_H), p.t.text_secondary);
    for (x, head) in [COL_A, COL_B].into_iter().zip(heads) {
        p.text(head, &fm.small, rect(x - 14.0, *y, x + 54.0, *y + HEAD_H), p.t.text_secondary);
    }
    let text_r = if heads[0].is_empty() { COL_B - 12.0 } else { COL_A - 12.0 };
    let mut ry = *y + HEAD_H;
    for (label, switches) in lines {
        p.fill(rect(X0 + 1.0, ry, X1 - 1.0, ry + 1.0), 0.0, p.t.track);
        p.text(label, &fm.row_title, rect(X0 + INSET, ry, text_r, ry + LINE_H), p.t.text);
        for (x, s) in [COL_A, COL_B].into_iter().zip(switches) {
            match *s {
                Some((on, Some(a))) => p.toggle(x, ry + (LINE_H - 20.0) / 2.0, on, a),
                Some((_, None)) => p.toggle_locked(x, ry + (LINE_H - 20.0) / 2.0),
                None => {}
            }
        }
        ry += LINE_H;
    }
    *y += h + GAP;
}

/// A status: a coloured dot and its name, a paragraph, and sometimes a button.
fn status(p: &mut Painter, y: &mut f32, tone: D2D1_COLOR_F, title: &str, about: &str, button: Option<(&str, Action)>) {
    let fm = p.fm;
    let text_h = p.wrapped_height(about, &fm.note, CONTENT_W - 2.0 * INSET);
    let h = 10.0 + 22.0 + 4.0 + text_h + if button.is_some() { 36.0 } else { 0.0 } + 12.0;
    let top = *y;
    p.card(X0, top, CONTENT_W, h);
    p.circle(X0 + INSET + 5.0, top + 21.0, 4.5, tone);
    p.text(title, &fm.status, rect(X0 + INSET + 16.0, top + 10.0, X1 - INSET, top + 32.0), p.t.text);
    let dy = top + 36.0;
    p.text(about, &fm.note, rect(X0 + INSET, dy, X1 - INSET, dy + text_h), p.t.text_secondary);
    if let Some((label, a)) = button {
        let w = p.text_width(label, &fm.seg) + 32.0;
        p.button(X1 - INSET, dy + text_h + 8.0, w.max(96.0), label, a);
    }
    *y += h + GAP;
}

/// Which of a section's readings show in the flyout and on the taskbar.
fn readings(p: &mut Painter, y: &mut f32, section: Section, cfg: &Config) {
    let lines: Vec<(String, [Switch; 2])> = METRICS
        .iter()
        .filter(|m| m.section == section)
        .map(|m| {
            let flyout = (cfg.flyout.iter().any(|i| i == m.id), Some(Action::Toggle(m.id, Target::Flyout)));
            let pinned = (cfg.pinned.iter().any(|i| i == m.id), Some(Action::Toggle(m.id, Target::Pinned)));
            (m.name.to_string(), [Some(flyout), Some(pinned)])
        })
        .collect();
    group(p, y, Mark::Glyph("\u{E7B3}"), "What to show");
    table(p, y, "Reading", ["Pop-up", "Taskbar"], &lines);
}

// ---- pages ----

fn general(p: &mut Painter, y: &mut f32, cfg: &Config, view: &View) {
    group(p, y, Mark::Glyph("\u{E7E8}"), "Startup");
    let about = view.autostart_msg.as_deref().unwrap_or("Open TaskbarHWM when you sign in.");
    switch(p, y, "Start with Windows", about, view.autostart, Action::Autostart(!view.autostart));

    group(p, y, Mark::Glyph("\u{E9D9}"), "Readings");
    let cur = cfg.interval_ms;
    choice(
        p,
        y,
        "Update speed",
        "How often the numbers refresh.",
        &[("0.5s", cur == 500, Action::Interval(500)), ("1s", cur == 1000, Action::Interval(1000)), ("2s", cur == 2000, Action::Interval(2000)), ("5s", cur == 5000, Action::Interval(5000))],
    );
    choice(p, y, "Temperature unit", "", &[("\u{00B0}C", !cfg.fahrenheit, Action::Fahrenheit(false)), ("\u{00B0}F", cfg.fahrenheit, Action::Fahrenheit(true))]);

    group(p, y, Mark::Glyph("\u{E7F4}"), "Displays");
    // The widget always shows on at least one display: the last one left on is locked.
    let last_one = view.displays.iter().filter(|d| d.on).count() <= 1;
    let mut lines: Vec<(String, [Switch; 2])> = vec![("All displays".to_string(), [None, Some((view.all_displays, Some(Action::DisplayAll(!view.all_displays))))])];
    for (i, d) in view.displays.iter().enumerate() {
        let action = (!(d.on && last_one)).then_some(Action::DisplayToggle(i));
        lines.push((d.label.clone(), [None, Some((d.on, action))]));
    }
    table(p, y, "Show the widget on", ["", "Widget"], &lines);
    note(
        p,
        y,
        match (view.displays.len() >= 2, last_one) {
            (true, true) => "At least one display must stay on.",
            (true, false) => "Other displays need \u{201C}Show my taskbar on all displays\u{201D} turned on in Windows.",
            (false, _) => "Connect another display to show the widget on it too.",
        },
    );
    if view.displays.len() < 2 {
        return;
    }

    group(p, y, Mark::Glyph("\u{E740}"), "Fullscreen apps");
    switch(
        p,
        y,
        "Move to another display",
        "While a game or video fills the screen the widget is on.",
        cfg.fullscreen_move,
        Action::FullscreenMove(!cfg.fullscreen_move),
    );
    // With two displays there is only one place to go; with more, pick one.
    if cfg.fullscreen_move && view.displays.len() >= 3 {
        let mut options = vec![("Any free", view.fullscreen_display.is_none(), Action::FullscreenDisplay(None))];
        for (i, d) in view.displays.iter().enumerate() {
            let short = d.label.split(" \u{00B7} ").next().unwrap_or(&d.label);
            options.push((short, view.fullscreen_display == Some(i), Action::FullscreenDisplay(Some(i))));
        }
        choice(p, y, "Move it to", "", &options);
    }
    if cfg.fullscreen_move && !view.other_taskbars {
        note(p, y, "Turn on \u{201C}Show my taskbar on all displays\u{201D} in Windows' taskbar settings for this to work.");
    }
}

fn appearance(p: &mut Painter, y: &mut f32, cfg: &Config) {
    let fm = p.fm;
    group(p, y, Mark::Glyph("\u{E8D2}"), "Text");
    let name = if cfg.font.is_empty() { fonts::DEFAULT_LABEL } else { cfg.font.as_str() };
    let w = (p.text_width(name, &fm.seg) + 44.0).min(230.0);
    let (right, mid) = setting(p, y, "Font", "For the widget and the pop-up.", w);
    let r = rect(right - w, mid - 15.0, right, mid + 15.0);
    p.hit(r, Action::PickFont);
    let fill = if p.hovered(p.map(r)) { p.t.hover_fill } else { p.t.track };
    p.fill(r, 4.0, fill);
    p.text(name, &fm.row_label, rect(r.left + 12.0, r.top, r.right - 30.0, r.bottom), p.t.text);
    p.text("\u{E76C}", &fm.icon_small, rect(r.right - 28.0, r.top, r.right - 6.0, r.bottom), p.t.text_secondary);

    group(p, y, Mark::Glyph("\u{E737}"), "Pop-up");
    // Lower tint opacity = more see-through. Buckets so a hand-edited value still highlights the nearest one.
    let bucket = if cfg.tint <= 120 { 0 } else if cfg.tint <= 180 { 1 } else { 2 };
    choice(
        p,
        y,
        "Transparency",
        "How much shows through the background.",
        &[("Clear", bucket == 0, Action::Tint(96)), ("Normal", bucket == 1, Action::Tint(150)), ("Frosted", bucket == 2, Action::Tint(205))],
    );
    switch(p, y, "Progress bars", "Under CPU and GPU usage.", cfg.cpu_gpu_bars, Action::CpuGpuBars(!cfg.cpu_gpu_bars));
}

/// How the taskbar widget is laid out.
fn widget(p: &mut Painter, y: &mut f32, cfg: &Config) {
    group(p, y, Mark::Glyph("\u{E8E9}"), "Size");
    let font = cfg.font_size;
    let (right, mid) = setting(p, y, "Text size", "", 96.0);
    p.stepper(right, mid - 14.0, &format!("{}", font as i32), (font > 9.0).then_some(Action::FontStep(-1)), (font < 15.0).then_some(Action::FontStep(1)));
    let gap = cfg.gap;
    let (right, mid) = setting(p, y, "Spacing", "Room between the values.", 96.0);
    p.stepper(right, mid - 14.0, &format!("{}", gap as i32), (gap > 2.0).then_some(Action::GapStep(-1)), (gap < 24.0).then_some(Action::GapStep(1)));

    group(p, y, Mark::Glyph("\u{E8EC}"), "Row labels");
    let style = cfg.label_style.as_str();
    choice(
        p,
        y,
        "Show",
        "What names each row.",
        &[("Icon", style == "icon", Action::Labels("icon")), ("Text", style == "text", Action::Labels("text")), ("Both", style == "both", Action::Labels("both"))],
    );
    switch(p, y, "Badge", "A tinted box behind each label.", cfg.label_badge, Action::Badge(!cfg.label_badge));

    group(p, y, Mark::Glyph("\u{E8CB}"), "Order");
    let rows: Vec<Chip> = shown_rows(cfg).into_iter().map(|s| (s.key(), s.label(), Some(s))).collect();
    chips(p, y, "Rows", ListKind::Rows, &rows, "Put a reading on the taskbar.");
    let cols: Vec<Chip> = metrics::visible_kinds(cfg).into_iter().map(|k| (k.key(), k.label(), None)).collect();
    chips(p, y, "Columns", ListKind::Cols, &cols, "Put a CPU, GPU or memory reading on the taskbar.");
    note(p, y, "Drag to reorder. Columns are the kinds of CPU, GPU and memory readings on the taskbar.");
}

/// A card holding one strip of draggable chips, or `empty` when there is nothing to order yet.
fn chips(p: &mut Painter, y: &mut f32, name: &str, list: ListKind, items: &[Chip], empty: &str) {
    const H: f32 = 70.0;
    let fm = p.fm;
    let top = *y;
    p.card(X0, top, CONTENT_W, H);
    p.text(name, &fm.desc, rect(X0 + INSET, top + 6.0, X1 - INSET, top + 26.0), p.t.text_secondary);
    let cy = top + 32.0;
    if items.is_empty() {
        p.text(empty, &fm.label, rect(X0 + INSET, cy, X1 - INSET, cy + CHIP_H), p.t.text_secondary);
    } else {
        p.chip_strip(X0 + INSET, cy, CONTENT_W - 2.0 * INSET, list, items);
    }
    *y += H + GAP;
}

fn gpu(p: &mut Painter, y: &mut f32, cfg: &Config, view: &View) {
    readings(p, y, Section::Gpu, cfg);
    if view.gpus.len() < 2 {
        return;
    }
    let lines: Vec<(String, [Switch; 2])> = view
        .gpus
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let flyout = (!g.hidden_in_flyout, Some(Action::GpuToggle(i, Target::Flyout)));
            let pinned = (g.on_taskbar, Some(Action::GpuToggle(i, Target::Pinned)));
            (short_gpu_name(&g.name), [Some(flyout), Some(pinned)])
        })
        .collect();
    group(p, y, Mark::Section(Section::Gpu), "Graphics cards");
    table(p, y, "Card", ["Pop-up", "Taskbar"], &lines);
    note(p, y, "With several cards on the taskbar they are labelled GPU1, GPU2 and so on.");
}

/// A graphics card's name without the maker and trademark marks, so the model fits beside the two toggles.
fn short_gpu_name(name: &str) -> String {
    let clean = name.replace("(R)", "").replace("(TM)", "");
    let short = ["NVIDIA ", "AMD ", "Intel "].iter().find_map(|maker| clean.strip_prefix(maker)).unwrap_or(&clean);
    short.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Connected local disks: which to show, and how to show their space.
fn disks(p: &mut Painter, y: &mut f32, cfg: &Config, view: &View) {
    group(p, y, Mark::Glyph("\u{E7B3}"), "What to show");
    if view.disks.is_empty() {
        setting(p, y, "No local disks found", "", 0.0);
    } else {
        let lines: Vec<(String, [Switch; 2])> = view
            .disks
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let flyout = (!cfg.disks_hidden.contains(&d.root), Some(Action::DiskToggle(i, Target::Flyout)));
                let pinned = (cfg.disks_pinned.contains(&d.root), Some(Action::DiskToggle(i, Target::Pinned)));
                (metrics::disk_name(d), [Some(flyout), Some(pinned)])
            })
            .collect();
        table(p, y, "Disk", ["Pop-up", "Taskbar"], &lines);
    }

    group(p, y, Mark::Glyph("\u{E790}"), "How it looks");
    let layout = cfg.disk_layout.as_str();
    choice(
        p,
        y,
        "Layout",
        "One section, or one per disk.",
        &[("Combined", layout == "combined", Action::DiskLayout("combined")), ("Split", layout == "split", Action::DiskLayout("split"))],
    );
    let style = cfg.disk_style.as_str();
    choice(
        p,
        y,
        "Space",
        "What is written per disk.",
        &[
            ("Used/total", style == "used_total", Action::DiskStyle("used_total")),
            ("% used", style == "percent", Action::DiskStyle("percent")),
            ("Free", style == "free", Action::DiskStyle("free")),
        ],
    );
}

fn network(p: &mut Painter, y: &mut f32, cfg: &Config, view: &View) {
    readings(p, y, Section::Net, cfg);
    group(p, y, Mark::Glyph("\u{E790}"), "How it looks");
    let unit = cfg.net_unit.as_str();
    choice(p, y, "Speed unit", "", &[("MB/s", unit == "bytes", Action::NetUnit("bytes")), ("Mbps", unit == "bits", Action::NetUnit("bits"))]);
    let layout = cfg.net_layout.as_str();
    choice(
        p,
        y,
        "Taskbar layout",
        "One row, or one per direction.",
        &[("Combined", layout == "combined", Action::NetLayout("combined")), ("Split", layout == "split", Action::NetLayout("split"))],
    );
    // Only offered when there are several.
    if view.adapters.len() >= 2 {
        let lines: Vec<(String, [Switch; 2])> = view
            .adapters
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let name = if a.connected { a.name.clone() } else { format!("{} (not connected)", a.name) };
                (name, [None, Some((a.included, Some(Action::NetAdapter(i))))])
            })
            .collect();
        group(p, y, Mark::Glyph("\u{EDA3}"), "Network adapters");
        table(p, y, "Adapter", ["", "Counted"], &lines);
        note(p, y, "The speeds are the total of the adapters that are on.");
    }
}

fn claude(p: &mut Painter, y: &mut f32, cfg: &Config, view: &View) {
    readings(p, y, Section::Claude, cfg);

    group(p, y, Mark::Glyph("\u{EC4A}"), "Usage limits");
    let (tone, title, about) = usage_status(p.t, view);
    status(p, y, tone, title, &about, None);
    let m = cfg.claude_poll_minutes;
    choice(
        p,
        y,
        "Check every",
        "",
        &[("1m", m == 1, Action::ClaudePoll(1)), ("2m", m == 2, Action::ClaudePoll(2)), ("5m", m == 5, Action::ClaudePoll(5)), ("10m", m == 10, Action::ClaudePoll(10))],
    );

    group(p, y, Mark::Glyph("\u{E756}"), "Terminal details");
    let (tone, title, about, button) = terminal_status(p.t, view);
    status(p, y, tone, title, &about, button);
}

/// What reading `claude /usage` has found.
fn usage_status(t: Theme, view: &View) -> (D2D1_COLOR_F, &'static str, String) {
    use crate::sensors::claude::Cli;
    let c = &view.claude;
    let age = c.polled.map(|at| (crate::sensors::claude::now_secs() - at).max(0));
    match c.cli {
        Cli::Idle => (t.text_secondary, "Not reading yet", "Turn on a Claude reading to start. Usage is read with Claude Code's /usage command.".into()),
        Cli::Checking => (t.warn, "Reading usage", "Asking Claude Code for your usage.".into()),
        Cli::Missing => (t.warn, "Claude Code not found", "Usage is read with Claude Code's /usage command. Install Claude Code and sign in with your Claude plan.".into()),
        Cli::NoLimits => (t.warn, "No usage limits", "Claude Code is signed out or uses an API key. Run claude in a terminal and /login with your Claude plan.".into()),
        // /usage couldn't be read (Claude Code missing, or its output changed): numbers from the terminal connection, if
        // there are any, take over.
        Cli::Failed if c.five_hour_pct.is_some() || c.weekly_pct.is_some() => (
            t.warn,
            "Using terminal data",
            "Claude Code's /usage couldn't be read, so these numbers come from the terminal connection and update only during terminal sessions.".into(),
        ),
        Cli::Failed => (t.bad, "Couldn't read usage", "Claude Code's /usage didn't answer in a way TaskbarHWM understands. Connecting the terminal details below gives a backup.".into()),
        Cli::Ok => (
            t.ok,
            "Live",
            format!(
                "{} Read from Claude Code's /usage, so chat, the desktop app and the terminal all count.",
                match age {
                    Some(a) if a >= 60 => format!("Updated {} ago.", metrics::countdown(a)),
                    _ => "Updated just now.".to_string(),
                }
            ),
        ),
    }
}

/// The optional status line connection, which adds context use and session cost for terminal sessions.
fn terminal_status(t: Theme, view: &View) -> (D2D1_COLOR_F, &'static str, String, Option<(&'static str, Action)>) {
    let c = &view.claude;
    let age = c.updated.map(|u| (crate::sensors::claude::now_secs() - u).max(0));
    let (tone, title, about, button): (_, _, String, Option<(&str, Action)>) = match (c.link, c.has_data()) {
        (Link::NoClaudeCode, _) => (t.text_secondary, "Claude Code not found", "Adds context and cost for terminal sessions, and a backup source for usage.".into(), None),
        (Link::OtherStatusLine, _) => (
            t.warn,
            "Another status line is in use",
            "TaskbarHWM leaves it alone. Remove it from Claude Code's settings.json to add context and cost here.".into(),
            None,
        ),
        (Link::NotConnected, _) => (
            t.text_secondary,
            "Not connected",
            "Adds context and cost for terminal sessions, and keeps usage working if Claude changes /usage. Nothing is sent anywhere.".into(),
            Some(("Connect Claude Code", Action::ClaudeConnect)),
        ),
        (Link::Connected, false) => (
            t.warn,
            "Connected, waiting for a session",
            "Context and cost appear after a reply in a Claude Code terminal session.".into(),
            Some(("Disconnect", Action::ClaudeDisconnect)),
        ),
        (Link::Connected, true) => (
            t.ok,
            "Connected",
            match age {
                Some(a) if a >= 60 => format!("Last update {} ago, from a Claude Code terminal session.", metrics::countdown(a)),
                _ => "Last update just now, from a Claude Code terminal session.".to_string(),
            },
            Some(("Disconnect", Action::ClaudeDisconnect)),
        ),
    };
    (tone, title, view.claude_msg.clone().unwrap_or(about), button)
}

/// The PawnIO driver: an at-a-glance status, what it's for, and Install when it's missing.
fn pawn(p: &mut Painter, y: &mut f32, view: &View) {
    let (tone, title): (D2D1_COLOR_F, String) = match (view.pawn, &view.setup) {
        (None, _) => (p.t.ok, "Active".into()),
        (Some(Unavailable::UnsupportedCpu), _) => (p.t.text_secondary, "Not supported on this CPU".into()),
        (Some(Unavailable::AccessDenied), _) => (p.t.warn, "Needs administrator".into()),
        (Some(_), SetupState::Working(t)) => (p.t.warn, t.to_string()),
        (Some(_), SetupState::Done { reboot: true }) => (p.t.warn, "Restart needed".into()),
        (Some(_), SetupState::Done { reboot: false }) => (p.t.warn, "Starting...".into()),
        (Some(Unavailable::NotInstalled), _) => (p.t.bad, "Not installed".into()),
        (Some(_), _) => (p.t.bad, "Unavailable".into()),
    };
    let message = match &view.setup {
        SetupState::Failed(m) => Some(m.clone()),
        SetupState::Done { reboot: true } => Some("Restart Windows to finish setting up the driver.".to_string()),
        _ => view.pawn_msg.clone(),
    };
    let about = message.unwrap_or_else(|| {
        if view.pawn.is_none() {
            "CPU temperature and power are available.".to_string()
        } else {
            "Needed for CPU temperature and power. Everything else works without it.".to_string()
        }
    });
    let installable = view.pawn == Some(Unavailable::NotInstalled) && matches!(view.setup, SetupState::Idle | SetupState::Failed(_));
    let label = if matches!(view.setup, SetupState::Failed(_)) { "Retry" } else { "Install driver" };
    group(p, y, Mark::Glyph("\u{EA86}"), "PawnIO driver");
    status(p, y, tone, &title, &about, installable.then_some((label, Action::InstallPawn)));
}

/// Version, and shortcuts to the settings file and the project page.
fn about(p: &mut Painter, y: &mut f32) {
    let fm = p.fm;
    group(p, y, Mark::Glyph("\u{ECAA}"), "TaskbarHWM");
    let (right, mid) = setting(p, y, "Version", "", 100.0);
    p.text(env!("CARGO_PKG_VERSION"), &fm.value, rect(right - 100.0, mid - 12.0, right, mid + 12.0), p.t.text);
    let (right, mid) = setting(p, y, "Settings file", "config.toml, in your AppData folder.", 88.0);
    p.button(right, mid - 14.0, 88.0, "Open", Action::OpenFolder);
    let (right, mid) = setting(p, y, "Source code", "Releases and issues are on GitHub.", 88.0);
    p.button(right, mid - 14.0, 88.0, "GitHub", Action::OpenUrl);
}

// ---- the font list ----

/// The fonts that match what has been typed, as (index for [`Action::SetFont`], name). Index 0 is the default.
fn matching<'a>(fonts: &'a [String], query: &str) -> Vec<(usize, &'a str)> {
    let q = query.to_lowercase();
    std::iter::once(fonts::DEFAULT_LABEL)
        .chain(fonts.iter().map(String::as_str))
        .enumerate()
        .filter(|(_, name)| name.to_lowercase().contains(&q))
        .collect()
}

/// The list the Font setting opens: type to narrow it down, each name written in its own font. Returns its height.
pub(super) fn font_list(p: &mut Painter, cfg: &Config, view: &View) -> f32 {
    let fm = p.fm;
    p.card(X0, 0.0, CONTENT_W, SEARCH_H);
    p.text("\u{E721}", &fm.icon_small, rect(X0 + 8.0, 0.0, X0 + 34.0, SEARCH_H), p.t.text_secondary);
    let text = rect(X0 + 40.0, 0.0, X1 - INSET, SEARCH_H);
    let caret = if view.query.is_empty() {
        p.text("Type to search", &fm.row_title, rect(text.left + 4.0, text.top, text.right, text.bottom), p.t.text_secondary);
        text.left
    } else {
        p.text(&view.query, &fm.row_title, text, p.t.text);
        // Trailing spaces count, so the cursor moves when one is typed.
        text.left + 1.0 + p.measure_text(&view.query, &fm.row_title, SEARCH_H).0
    };
    if view.caret {
        p.fill(rect(caret, 11.0, caret + 1.0, SEARCH_H - 11.0), 0.0, p.t.text);
    }
    let top = SEARCH_H + 8.0;

    let shown = matching(&view.fonts, &view.query);
    if shown.is_empty() {
        let mut y = top;
        note(p, &mut y, "No installed font has that name.");
        return y;
    }
    let h = shown.len() as f32 * FONT_ROW_H + 8.0;
    p.card(X0, top, CONTENT_W, h);
    let mut ry = top + 4.0;
    for (index, name) in shown {
        let r = rect(X0 + 4.0, ry, X1 - 4.0, ry + FONT_ROW_H);
        ry += FONT_ROW_H;
        // Hundreds of fonts may be installed: only the ones in view are loaded and drawn.
        if !p.visible(&p.map(r)) {
            continue;
        }
        let selected = if index == 0 { cfg.font.is_empty() } else { cfg.font == name };
        p.hit(r, Action::SetFont(index));
        if selected || p.hovered(p.map(r)) {
            p.fill(r, 4.0, p.t.hover_fill);
        }
        let family = if index == 0 { "" } else { name };
        let sample = p.sample(family);
        p.text(name, sample.as_ref().unwrap_or(&fm.row_title), rect(r.left + 10.0, r.top, r.right - 34.0, r.bottom), p.t.text);
        if selected {
            p.text("\u{E73E}", &fm.icon_small, rect(r.right - 30.0, r.top, r.right - 8.0, r.bottom), p.t.accent);
        }
    }
    top + h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_names_lose_the_maker_and_trademarks() {
        assert_eq!(short_gpu_name("NVIDIA GeForce RTX 5070"), "GeForce RTX 5070");
        assert_eq!(short_gpu_name("AMD Radeon(TM) Graphics"), "Radeon Graphics");
        assert_eq!(short_gpu_name("Intel(R) UHD Graphics 770"), "UHD Graphics 770");
    }

    #[test]
    fn font_search_ignores_case_and_keeps_indices() {
        let fonts = vec!["Arial".to_string(), "Consolas".to_string(), "Segoe UI".to_string()];
        assert_eq!(matching(&fonts, "CON"), [(2, "Consolas")]);
        assert_eq!(matching(&fonts, "segoe"), [(0, fonts::DEFAULT_LABEL), (3, "Segoe UI")]);
        assert_eq!(matching(&fonts, "").len(), 4);
    }
}
