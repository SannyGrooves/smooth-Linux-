//! What each piece of glass shows. Views only read the state.
use crate::bus::Note;
use crate::draw::{Canvas, Painter};
use crate::glyphs as g;
use crate::sound::BUFFERS;
use crate::state::*;
use crate::sys;
use crate::ui::*;
use smooth_core::config::{DiskShows, Island};
use smooth_core::date::{self, Date};
use smooth_core::i18n::{self, tr};
use smooth_core::layout::{self, Item};
use smooth_core::{rect, Rect};
use std::rc::Rc;

/// Height of the islands, and what is left free around them.
pub const ISLAND: f32 = 40.0;
pub const EDGE: f32 = 8.0;
pub const BAR: f32 = ISLAND + 2.0 * EDGE;
const GAP: f32 = 8.0;

// ---- The bar ----

fn volume_glyph(st: &State) -> &'static str {
    if st.sound.as_ref().is_none_or(|s| s.muted || s.volume <= 0.001) {
        g::SPEAKER_OFF
    } else {
        g::SPEAKER
    }
}
fn percent(v: f32) -> String {
    i18n::percent((v * 100.0).round() as i32)
}
/// The islands that have something to show on Linux, in the user's order.
fn islands(st: &State) -> Vec<Island> {
    let shown = |i: &Island| match i {
        Island::Disk | Island::Memory | Island::Cpu | Island::Network | Island::Status | Island::Pill | Island::Apps | Island::ShowDesktop => true,
        Island::Tray => false,
        _ => false,
    };
    let mut all: Vec<Island> = st.cfg.bar.order.iter().copied().filter(shown).collect();
    // The tray has its place next to the clock, unless the user moved it.
    if st.tray.iter().any(|i| !i.passive) {
        let own = st.cfg.bar.order.iter().filter(|i| shown(i) || **i == Island::Tray).position(|i| *i == Island::Tray);
        let at = own.or(all.iter().position(|i| *i == Island::Status)).unwrap_or(0);
        all.insert(at.min(all.len()), Island::Tray);
    }
    all
}
/// The apps of one screen.
fn tasks_on(st: &State, output: Option<&str>) -> Vec<smooth_core::tasks::Task> {
    use smooth_core::config::AppsOn;
    match output.filter(|_| st.cfg.bar.all_screens && st.cfg.bar.apps_on == AppsOn::Own) {
        Some(name) => smooth_core::tasks::only(&st.tasks, true, |w| st.window(w).is_some_and(|w| w.outputs.iter().any(|o| o == name))),
        None => st.tasks.clone(),
    }
}
fn slot(st: &State) -> f32 {
    st.cfg.bar.icon_size + 12.0
}

/// What the pill says, with its glyph and how much of something it stands for.
fn pill_words(st: &State) -> (&'static str, String, String, Option<f32>) {
    match st.pill() {
        Pill::Flash => match st.flash.as_ref().map(|f| &f.0) {
            Some(Flash::Volume) => {
                let s = st.sound.clone().unwrap_or_default();
                if s.muted {
                    (g::SPEAKER_OFF, tr("Muted").into(), String::new(), Some(0.0))
                } else {
                    (g::SPEAKER, String::new(), percent(s.volume), Some(s.volume))
                }
            }
            Some(Flash::Mic) => (g::MIC, if st.sound.as_ref().is_some_and(|s| s.mic_muted) { tr("Muted") } else { tr("On") }.into(), String::new(), None),
            Some(Flash::Brightness) => {
                let v = st.light.as_ref().map_or(0.0, |l| l.level);
                (g::SUN, String::new(), percent(v), Some(v))
            }
            Some(Flash::Note(id)) => {
                let n = st.notes.iter().find(|n| n.id == *id).cloned().unwrap_or_default();
                (g::BELL, if n.title.is_empty() { n.app } else { n.title }, n.body, None)
            }
            Some(Flash::Words(w)) => (g::BELL, w.clone(), String::new(), None),
            None => (g::BELL, String::new(), String::new(), None),
        },
        Pill::Timer => {
            let left = st.timer_left().unwrap_or(0);
            (
                if st.timer.focus { g::TARGET } else { g::TIMER },
                date::countdown(left),
                if st.timer.paused { tr("Paused").into() } else { String::new() },
                Some(left as f32 / st.timer.total.max(1) as f32),
            )
        }
        Pill::Media => st.track.as_ref().map_or((g::MUSIC, String::new(), String::new(), None), |t| (g::MUSIC, t.title.clone(), t.artist.clone(), None)),
        Pill::Event => st.soon().map_or((g::CALENDAR, String::new(), String::new(), None), |e| (g::CALENDAR, e.title.clone(), tr("in {}").replace("{}", &i18n::span(e.start - st.now)), None)),
        Pill::Idle => (g::MUSIC, greeting(st).into(), String::new(), None),
    }
}
fn greeting(st: &State) -> &'static str {
    tr(match date::minutes(st.now) / 60 {
        5..12 => "Good morning",
        12..18 => "Good afternoon",
        18..23 => "Good evening",
        _ => "Good night",
    })
}

fn width(ui: &mut Ui, i: Island, output: Option<&str>) -> f32 {
    let st = ui.st;
    match i {
        Island::Cpu => 124.0,
        Island::Memory => 58.0 + ui.measure(&sys::bytes(st.stats.memory.0), 12.0, 400) + 44.0,
        Island::Disk => 64.0 + ui.measure(&sys::bytes(st.stats.disk.0), 13.0, 600) + ui.measure(tr("free"), 12.0, 400),
        // As wide as the longest speed, so that the bar does not twitch with every reading.
        Island::Network => 188.0,
        Island::Status => {
            let mut w = 14.0 + 22.0 + 22.0 + 12.0 + ui.measure(&day(st), 12.5, 400) + 9.0 + ui.measure(&st.clock(), 13.5, 600) + 14.0;
            if let Some(b) = &st.battery {
                w += 28.0 + ui.measure(&percent(b.percent as f32 / 100.0), 12.5, 400) + 6.0;
            }
            w.ceil()
        }
        Island::Tray => 12.0 + st.tray.iter().filter(|i| !i.passive).count() as f32 * 30.0,
        Island::ShowDesktop => ISLAND,
        Island::Apps => 12.0 + (1 + tasks_on(st, output).len()) as f32 * slot(st),
        Island::Pill => {
            let (_, a, b, level) = pill_words(st);
            let bar = if level.is_some() && a.is_empty() { 104.0 } else { 0.0 };
            let words = ui.measure(&a, 13.0, 600) + bar + if b.is_empty() { 0.0 } else { 8.0 + ui.measure(&b, 12.0, 400) };
            (words + 60.0).clamp(150.0, if st.pill() == Pill::Flash { 520.0 } else { 320.0 }).ceil()
        }
        _ => 0.0,
    }
}
/// How wide the pill wants to be for what it says now.
pub fn pill_width(ui: &mut Ui) -> f32 {
    width(ui, Island::Pill, None)
}
fn day(st: &State) -> String {
    let d = st.today();
    format!("{} {}", i18n::capital(i18n::weekday_short(d.weekday())), d.d)
}

/// Where the islands of a bar go. What does not fit is left out: first the readings, then apps.
pub fn row(ui: &mut Ui, w: f32, output: Option<&str>) -> Vec<layout::Placed<Island>> {
    let mut items: Vec<Item<Island>> = islands(ui.st).into_iter().map(|kind| Item { kind, w: width(ui, kind, output) }).collect();
    if let (Some(w), Some(pill)) = (ui.pill, items.iter_mut().find(|i| i.kind == Island::Pill)) {
        pill.w = w;
    }
    let total = |v: &[Item<Island>]| v.iter().map(|i| i.w + GAP).sum::<f32>() + GAP;
    for less in [Island::Network, Island::Disk, Island::Memory, Island::Cpu, Island::ShowDesktop, Island::Tray] {
        if total(&items) > w {
            items.retain(|i| i.kind != less);
        }
    }
    let over = (total(&items) - w).max(0.0);
    let slot = slot(ui.st);
    if let Some(apps) = items.iter_mut().find(|i| i.kind == Island::Apps) {
        apps.w -= ((over / slot).ceil() * slot).min(apps.w - 12.0 - slot);
    }
    layout::row(&items, w, GAP)
}

/// The glass under an island or a panel.
pub fn glass(canvas: &mut Canvas, st: &State, r: Rect, radius: f32) {
    let c = &st.palette;
    canvas.shade(r, radius, c.tint.0, c.tint.1);
    canvas.outline(r, radius, 1.0, c.rim);
}

/// Draws the bar of one screen. Returns the islands, which are also what takes clicks.
pub fn bar(ui: &mut Ui, w: f32, output: Option<&str>) -> Vec<(Island, Rect)> {
    let st = ui.st;
    let placed = row(ui, w, output);
    let mut out = vec![];
    for p in placed {
        let r = rect(p.x, EDGE, p.w, ISLAND);
        glass(&mut ui.canvas, st, r, ISLAND / 2.0);
        island(ui, p.kind, r, output);
        out.push((p.kind, r));
    }
    out
}

fn load_colour(ui: &Ui, v: f32) -> smooth_core::color::Color {
    if v > 0.9 {
        ui.c.bad
    } else if v > 0.75 {
        ui.c.warn
    } else {
        ui.c.accent
    }
}

fn island(ui: &mut Ui, i: Island, r: Rect, output: Option<&str>) {
    let (st, c) = (ui.st, ui.c);
    let radius = ISLAND / 2.0;
    let mut a = r.inset(12.0, 0.0);
    let gauge = |ui: &mut Ui, a: &mut Rect, v: f32, glyph| {
        let q = a.cut_left(24.0).center(24.0, 24.0);
        let colour = load_colour(ui, v);
        ui.canvas.ring(q, 2.5, 1.0, c.track);
        ui.canvas.ring(q, 2.5, v, colour);
        ui.glyph(glyph, q, 12.0, c.dim);
        a.cut_left(8.0);
    };
    match i {
        Island::Cpu => {
            ui.spot(r, radius, tr("Processor"), Act::None);
            ui.glyph(g::CHIP, a.cut_left(18.0), 17.0, c.dim);
            a.cut_left(7.0);
            ui.text(&percent(st.stats.cpu), a.cut_left(36.0), 13.0, 600, c.text);
            ui.canvas.graph(rect(a.x + 2.0, r.cy() - 8.0, a.w - 4.0, 16.0), &st.stats.history, load_colour(ui, st.stats.cpu));
        }
        Island::Memory => {
            let (used, all) = st.stats.memory;
            let v = used as f32 / all.max(1) as f32;
            ui.spot(r, radius, tr("Memory"), Act::None);
            gauge(ui, &mut a, v, g::MEMORY);
            ui.text(&percent(v), a.cut_left(38.0), 13.0, 600, c.text);
            ui.right(&sys::bytes(used), a, 12.0, 400, c.dim);
        }
        Island::Disk => {
            let (free, all) = st.stats.disk;
            ui.spot(r, radius, tr("Disk"), Act::None);
            // Linux tells how busy a disk is only by numbers that need the administrator's view, so this is always the space.
            let _ = DiskShows::Free;
            gauge(ui, &mut a, 1.0 - free as f32 / all.max(1) as f32, g::DISK);
            let text = sys::bytes(free);
            let w = ui.measure(&text, 13.0, 600);
            ui.text(&text, a.cut_left(w + 5.0), 13.0, 600, c.text);
            ui.text(tr("free"), a, 12.0, 400, c.dim);
        }
        Island::Network => {
            ui.spot(r, radius, tr("Network"), Act::Network);
            for (arrow, v) in [("↓", st.stats.down), ("↑", st.stats.up)] {
                let mut half = a.cut_left(82.0);
                ui.text(arrow, half.cut_left(14.0), 12.5, 600, c.accent);
                ui.text(&format!("{}/s", sys::bytes(v)), half, 12.0, 400, c.text);
            }
        }
        Island::Status => {
            ui.spot(r, radius, tr("Quick settings"), Act::Open(What::Quick));
            a = r.inset(14.0, 0.0);
            let net = if st.net.wireless { g::WIFI } else { g::WIRED };
            ui.glyph(net, a.cut_left(22.0), 16.0, if st.net.online { c.text } else { c.faint });
            ui.glyph(volume_glyph(st), a.cut_left(22.0), 16.0, c.text);
            if let Some(b) = &st.battery {
                let q = a.cut_left(28.0).center(20.0, 20.0);
                ui.glyph(g::BATTERY, q, 20.0, c.text);
                let colour = if b.charging {
                    c.good
                } else if b.percent <= 15 {
                    c.bad
                } else {
                    c.text
                };
                ui.canvas.fill(rect(q.x + 3.4, q.cy() - 2.4, 10.6 * b.percent as f32 / 100.0, 4.8), 1.0, colour);
                let text = percent(b.percent as f32 / 100.0);
                let w = ui.measure(&text, 12.5, 400);
                ui.text(&text, a.cut_left(w + 6.0), 12.5, 400, c.dim);
            }
            a.cut_left(12.0);
            let clock = st.clock();
            let w = ui.measure(&clock, 13.5, 600);
            ui.text(&clock, a.cut_right(w + 1.0), 13.5, 600, c.text);
            ui.text(&day(st), a, 12.5, 400, c.dim);
        }
        Island::Pill => pill(ui, r),
        Island::Tray => {
            a = r.inset(6.0, 0.0);
            for t in st.tray.iter().filter(|t| !t.passive) {
                let q = a.cut_left(30.0).center(28.0, 28.0);
                let pic = q.center(20.0, 20.0);
                let px = (20.0 * ui.canvas.k).round() as u32;
                match (&t.picture, st.picture(&t.icon, px)) {
                    (_, Some(p)) if !t.icon.is_empty() => ui.canvas.stamp(&p, pic, 1.0),
                    (Some(p), _) => {
                        // Theirs has one size for all screens.
                        let small = scaled(p, px);
                        ui.canvas.stamp(&small, pic, 1.0)
                    }
                    _ => ui.letter(&t.title, pic),
                }
                let menu = Act::TrayMenu(t.key.clone());
                let act = if t.only_menu { menu.clone() } else { Act::Tray(t.key.clone()) };
                ui.spot(q, 9.0, &t.title, act).alt = menu;
            }
        }
        Island::ShowDesktop => {
            ui.icon_button(r, g::WINDOW, tr("Show desktop"), Act::ShowDesktop);
        }
        Island::Apps => {
            let slot = slot(st);
            a = r.inset(6.0, 0.0);
            let q = a.cut_left(slot).center(slot - 2.0, slot - 4.0);
            ui.glyph(g::APPS, q, st.cfg.bar.icon_size - 5.0, c.accent);
            ui.spot(q, 11.0, tr("Start"), Act::Open(What::Start));
            let tasks = tasks_on(st, output);
            let room = (a.w / slot).round() as usize;
            for t in tasks.iter().take(room) {
                let q = a.cut_left(slot).center(slot - 2.0, slot - 4.0);
                let active = t.windows.iter().any(|w| st.window(*w).is_some_and(|w| w.active));
                if active {
                    ui.canvas.fill(q, 11.0, c.raised.alpha(c.raised.a * 0.6));
                }
                let size = st.cfg.bar.icon_size;
                ui.app(&t.id, rect(q.cx() - size / 2.0, q.cy() - size / 2.0 - 1.0, size, size));
                if !t.windows.is_empty() {
                    let w = if active { 14.0 } else { 4.0 + 3.0 * (t.windows.len().min(3) - 1) as f32 };
                    ui.canvas.fill(rect(q.cx() - w / 2.0, r.bottom() - 5.0, w, 3.0), 1.5, if active { c.accent } else { c.dim });
                }
                ui.spot(q, 11.0, &st.app_name(&t.id), Act::Task(t.id.clone())).alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            }
        }
        _ => {}
    }
}
fn scaled(p: &resvg::tiny_skia::Pixmap, px: u32) -> resvg::tiny_skia::Pixmap {
    use resvg::tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
    let Some(mut out) = Pixmap::new(px.max(1), px.max(1)) else { return p.clone() };
    let k = px as f32 / p.width() as f32;
    out.draw_pixmap(0, 0, p.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() }, Transform::from_scale(k, k), None);
    out
}

fn pill(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (glyph, main, more, level) = pill_words(st);
    let act = match &st.flash {
        Some((Flash::Note(id), _)) => Act::Note(*id),
        _ => Act::Open(What::Home),
    };
    ui.spot(r, ISLAND / 2.0, tr("Home"), act);
    let mut a = r.inset(14.0, 0.0);
    let lead = a.cut_left(18.0);
    let note = match &st.flash {
        Some((Flash::Note(id), _)) => st.notes.iter().find(|n| n.id == *id),
        _ => None,
    };
    match (st.pill(), note) {
        (Pill::Media, _) if st.cover.is_some() => {
            if let Some(p) = &st.cover {
                let px = (22.0 * ui.canvas.k).round() as u32;
                ui.canvas.stamp(&scaled(p, px), lead, 1.0);
            }
        }
        (Pill::Timer, _) => {
            ui.canvas.ring(lead.center(20.0, 20.0), 2.5, 1.0, c.track);
            ui.canvas.ring(lead.center(20.0, 20.0), 2.5, level.unwrap_or(0.0), c.accent);
        }
        (_, Some(n)) => note_icon(ui, n, lead.center(20.0, 20.0)),
        (Pill::Idle, _) => ui.canvas.fill(lead.center(8.0, 8.0), 4.0, c.accent),
        _ => ui.glyph(glyph, lead, 17.0, c.accent),
    }
    a.cut_left(9.0);
    if main.is_empty() {
        let v = level.unwrap_or(0.0).min(1.0);
        let track = a.cut_left(104.0).center(100.0, 5.0);
        ui.canvas.fill(track, 2.5, c.track);
        ui.canvas.fill(rect(track.x, track.y, track.w * v, 5.0), 2.5, c.accent);
        ui.right(&more, a, 12.5, 600, c.text);
        return;
    }
    let w = ui.measure(&main, 13.0, 600) + 1.0;
    if more.is_empty() {
        ui.center(&main, a, 13.0, 600, c.text);
    } else {
        // The first words matter more, but both get something.
        let other = ui.measure(&more, 12.0, 400) + 9.0;
        let w = w.min((a.w - other).max(a.w * 0.6));
        ui.text(&main, a.cut_left(w), 13.0, 600, c.text);
        a.cut_left(8.0);
        ui.text(&more, a, 12.0, 400, c.dim);
    }
}
fn note_icon(ui: &mut Ui, n: &Note, r: Rect) {
    let px = (r.w * ui.canvas.k).round() as u32;
    let name = if n.icon.is_empty() { smooth_core::i18n::capital(&n.app).to_lowercase() } else { n.icon.clone() };
    match ui.st.picture(&name, px) {
        Some(p) => ui.canvas.stamp(&p, r, 1.0),
        None => ui.glyph(g::BELL, r, r.w * 0.8, ui.c.accent),
    }
}

// ---- Panels ----

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
const HIT: f32 = 50.0;
const LINE: f32 = 34.0;

/// Size of a panel in units, no larger than the room there is.
pub fn size(ui: &mut Ui, w: &What, room: (f32, f32)) -> (f32, f32) {
    let st = ui.st;
    let (w, h) = match w {
        What::Start => (640.0, 560.0),
        What::Home => (460.0, home_height(st)),
        What::Quick => (384.0, quick_height(st)),
        What::Menu(m) => {
            let lines = menu(st, m);
            let widest = lines.iter().map(|l| ui.measure(&l.label, 13.0, 400) + l.depth as f32 * 14.0).fold(0.0, f32::max);
            ((widest + 66.0).clamp(190.0, 360.0), 12.0 + lines.iter().map(MenuLine::height).sum::<f32>())
        }
    };
    (w.min(room.0 - 16.0), h.min(room.1 - 16.0))
}
pub fn radius(w: &What) -> f32 {
    if matches!(w, What::Menu(_)) {
        18.0
    } else {
        28.0
    }
}
pub fn panel(ui: &mut Ui, w: &What, r: Rect) {
    match w {
        What::Start => start(ui, r.inset(PAD, PAD)),
        What::Home => home(ui, r.inset(PAD, PAD)),
        What::Quick => quick(ui, r.inset(16.0, 16.0)),
        What::Menu(m) => draw_menu(ui, m, r.inset(6.0, 6.0)),
    }
}

fn pinned(st: &State) -> Vec<String> {
    st.cfg.bar.start_pins.clone().unwrap_or_else(|| st.pins())
}
fn start(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.field(a.cut_top(48.0), Field::Search, tr("Search"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if !st.draft(Field::Search).trim().is_empty() {
        for (i, h) in st.hits.iter().enumerate() {
            let r = a.cut_top(HIT);
            if r.h < HIT {
                break;
            }
            let q = r.inset(0.0, 1.5);
            if i == st.selected {
                ui.canvas.fill(q, 13.0, c.raised);
            }
            let s = ui.spot(q, 13.0, &h.title, Act::Result(i));
            if let Icon::App(id) = &h.icon {
                s.alt = Act::Open(What::Menu(Menu::StartApp(id.clone())));
            }
            let mut r = q.inset(10.0, 0.0);
            ui.icon(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
            r.cut_left(12.0);
            let w = ui.measure(&h.sub, 12.0, 400) + 4.0;
            ui.right(&h.sub, r.cut_right(w), 12.0, 400, c.faint);
            r.cut_right(10.0);
            ui.text(&h.title, r, 13.5, 600, c.text);
        }
        return;
    }
    let mut foot = a.cut_bottom(36.0);
    a.cut_bottom(10.0);
    let pins = pinned(st);
    let apps: Vec<&str> = if st.cfg.search.all_apps { st.apps.iter().map(|a| a.id.as_str()).collect() } else { vec![] };
    let rows = |n: usize| n.div_ceil(COLS) as f32 * TILE;
    let height = 30.0 + rows(pins.len().max(1)) + if apps.is_empty() { 0.0 } else { 34.0 + rows(apps.len()) };
    ui.list(a, height, |ui, mut a| {
        ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        if pins.is_empty() {
            ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
        }
        tiles(ui, &mut a, pins.iter().map(String::as_str));
        if !apps.is_empty() {
            ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
            tiles(ui, &mut a, apps.iter().copied());
        }
    });
    let name = if st.cfg.general.name.is_empty() { std::env::var("USER").unwrap_or_default() } else { st.cfg.general.name.clone() };
    let pic = foot.cut_left(30.0).center(30.0, 30.0);
    ui.canvas.fill(pic, 15.0, c.accent);
    let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    foot.cut_left(10.0);
    ui.text(&name, foot, 13.0, 600, c.text);
}
fn tiles<'x>(ui: &mut Ui, a: &mut Rect, ids: impl Iterator<Item = &'x str>) {
    let ids: Vec<&str> = ids.collect();
    for row in ids.chunks(COLS) {
        let line = a.cut_top(TILE);
        if !ui.visible(line) {
            continue;
        }
        for (id, r) in row.iter().zip(line.columns(COLS, 0.0)) {
            let name = ui.st.app_name(id);
            let q = r.inset(4.0, 3.0);
            ui.spot(q, 16.0, &name, Act::Launch(id.to_string())).alt = Act::Open(What::Menu(Menu::StartApp(id.to_string())));
            ui.app(id, rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
            ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
        }
    }
}

const LIST: f32 = 200.0;
/// The events of the day in view, with their place in the whole list.
fn events_of(st: &State) -> Vec<(usize, &smooth_core::store::OwnEvent)> {
    let mut v: Vec<_> = st.events.iter().enumerate().filter(|(_, e)| Date::of(e.start) == st.day).collect();
    v.sort_by_key(|e| e.1.start);
    v.truncate(4);
    v
}
fn home_height(st: &State) -> f32 {
    let h = &st.cfg.home;
    let mut y = 2.0 * PAD + 44.0;
    y += if h.media && st.track.is_some() { 126.0 } else { 0.0 };
    y += if h.timer { 62.0 } else { 0.0 };
    y += if h.todo || h.notifications { 12.0 + 36.0 + 8.0 + LIST } else { 0.0 };
    y += if h.calendar { 12.0 + 30.0 + 62.0 + events_of(st).len() as f32 * 40.0 + 44.0 } else { 0.0 };
    y
}
fn home(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut head = a.cut_top(44.0);
    let clock = st.clock();
    let w = ui.measure(&clock, 28.0, 600) + 2.0;
    ui.right(&clock, head.cut_right(w), 28.0, 600, c.text);
    let hello = if st.cfg.general.name.is_empty() { greeting(st).to_string() } else { format!("{}, {}", greeting(st), st.cfg.general.name) };
    ui.text(&hello, head.cut_top(25.0), 18.0, 600, c.text);
    ui.text(&i18n::capital(&i18n::long_date(st.today())), head, 12.5, 400, c.dim);
    let h = &st.cfg.home;
    if let Some(t) = st.track.as_ref().filter(|_| h.media) {
        a.cut_top(12.0);
        player(ui, t, a.cut_top(114.0));
    }
    if h.timer {
        a.cut_top(12.0);
        timer(ui, a.cut_top(50.0));
    }
    let calendar = if h.calendar { 12.0 + 30.0 + 62.0 + events_of(st).len() as f32 * 40.0 + 44.0 } else { 0.0 };
    let mut low = a.cut_bottom(calendar);
    if h.todo || h.notifications {
        a.cut_top(12.0);
        let tab = if !h.notifications || (st.tab == Tab::Todo && h.todo) { Tab::Todo } else { Tab::Notes };
        let bar = a.cut_top(36.0);
        ui.canvas.fill(bar, 13.0, c.well);
        let open = st.todos.iter().filter(|t| !t.done).count();
        let all = [(Tab::Todo, tr("To do"), open, h.todo), (Tab::Notes, tr("Notifications"), st.notes.len(), h.notifications)];
        let all: Vec<_> = all.into_iter().filter(|t| t.3).collect();
        for ((which, name, n, _), r) in all.iter().zip(bar.inset(3.0, 3.0).columns(all.len(), 3.0)) {
            if *which == tab {
                ui.canvas.fill(r, 10.0, c.raised);
            }
            let label = if *n > 0 { format!("{name}  {n}") } else { name.to_string() };
            ui.center(&label, r, 12.5, 600, if *which == tab { c.text } else { c.dim });
            ui.spot(r, 10.0, &label, Act::Tab(*which));
        }
        a.cut_top(8.0);
        match tab {
            Tab::Todo => todo(ui, a),
            Tab::Notes => notes(ui, a),
        }
    }
    if h.calendar {
        low.cut_top(12.0);
        agenda(ui, low);
    }
}
fn player(ui: &mut Ui, t: &crate::bus::Track, r: Rect) {
    let c = ui.c;
    ui.card(r, 18.0);
    let mut a = r.inset(12.0, 12.0);
    let pic = a.cut_left(90.0);
    match &ui.st.cover {
        Some(p) => {
            let px = (90.0 * ui.canvas.k).round() as u32;
            ui.canvas.stamp(&scaled(p, px), pic, 1.0);
        }
        None => {
            ui.canvas.fill(pic, 12.0, c.track);
            ui.glyph(g::MUSIC, pic, 34.0, c.dim);
        }
    }
    a.cut_left(14.0);
    ui.text(&t.title, a.cut_top(20.0), 14.5, 600, c.text);
    ui.text(if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist }, a.cut_top(18.0), 12.0, 400, c.dim);
    let line = a.cut_top(16.0);
    if t.length > 0.0 {
        let track = line.center(line.w, 4.0);
        ui.canvas.fill(track, 2.0, c.track);
        ui.canvas.fill(rect(track.x, track.y, track.w * (t.now() / t.length) as f32, 4.0), 2.0, c.accent);
        ui.spot(line, 4.0, tr("Position"), Act::Slide(Slide::Track));
        ui.text(&date::countdown(t.now() as i64), a, 11.5, 400, c.dim);
        ui.right(&date::countdown(t.length as i64), a, 11.5, 400, c.dim);
    }
    let mid = a.center(132.0, 34.0).columns(3, 10.0);
    ui.icon_button(mid[0].center(34.0, 34.0), g::PREVIOUS, tr("Previous"), Act::Player("Previous"));
    let play = mid[1].center(34.0, 34.0);
    ui.canvas.fill(play, 17.0, c.text);
    ui.glyph(if t.playing { g::PAUSE } else { g::PLAY }, play, 17.0, c.solid);
    ui.spot(play, 17.0, if t.playing { tr("Pause") } else { tr("Play") }, Act::Player("PlayPause"));
    ui.icon_button(mid[2].center(34.0, 34.0), g::NEXT, tr("Next"), Act::Player("Next"));
}
fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r, 16.0);
    let mut a = r.inset(8.0, 8.0);
    if let Some(left) = st.timer_left() {
        ui.glyph(if st.timer.focus { g::TARGET } else { g::TIMER }, a.cut_left(30.0), 18.0, c.accent);
        ui.button(a.cut_right(90.0), None, tr("End"), Kind::Normal, Act::StopTimer);
        a.cut_right(8.0);
        ui.button(a.cut_right(110.0), None, if st.timer.paused { tr("Continue") } else { tr("Pause") }, Kind::Primary, Act::Pause);
        ui.text(&date::countdown(left), a, 17.0, 600, c.text);
        return;
    }
    let focus = format!("{} {}", tr("Focus"), st.cfg.home.focus_minutes);
    let w = ui.measure(&focus, 12.5, 600) + 48.0;
    ui.button(a.cut_right(w), Some(g::TARGET), &focus, Kind::Primary, Act::Focus);
    for m in [15, 5] {
        a.cut_right(6.0);
        let label = i18n::exact(m * 60);
        ui.button(a.cut_right(56.0), None, &label, Kind::Normal, Act::Timer(m * 60));
    }
    a.cut_right(8.0);
    ui.field(a, Field::Timer, tr("Timer: 1h 30…"), Some(g::TIMER), 13.0);
}
fn todo(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.field(a.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::PLUS), 13.0);
    a.cut_bottom(8.0);
    if st.todos.is_empty() {
        return ui.center(tr("Write down what you must not forget"), a, 13.0, 400, c.faint);
    }
    ui.list(a, st.todos.len() as f32 * LINE, |ui, mut a| {
        for (i, t) in st.todos.iter().enumerate() {
            let mut r = a.cut_top(LINE);
            if !ui.visible(r) {
                continue;
            }
            ui.close(r.cut_right(30.0), tr("Delete"), Act::DeleteTodo(i));
            ui.spot(r.inset(0.0, 1.0), 10.0, &t.text, Act::Check(i));
            let tick = r.cut_left(34.0).center(18.0, 18.0);
            if t.done {
                ui.canvas.fill(tick, 6.0, c.accent);
                ui.glyph(g::CHECK, tick, 14.0, c.on_accent);
            } else {
                ui.canvas.outline(tick, 6.0, 1.5, c.faint);
            }
            ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
        }
    });
}
fn notes(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    const NOTE: f32 = 52.0;
    if st.notes.is_empty() {
        ui.center(tr("No notifications"), a, 13.0, 400, c.faint);
        return;
    }
    ui.button(a.cut_bottom(32.0), Some(g::TRASH), tr("Clear everything"), Kind::Normal, Act::DismissAll);
    a.cut_bottom(8.0);
    // The first of its own buttons fits into the line, the rest are for the click on it.
    ui.list(a, st.notes.len() as f32 * NOTE, |ui, mut a| {
        for n in &st.notes {
            let line = a.cut_top(NOTE);
            if !ui.visible(line) {
                continue;
            }
            let mut r = line.inset(0.0, 2.0);
            ui.card(r, 13.0);
            ui.close(r.cut_right(32.0), tr("Dismiss"), Act::Dismiss(n.id));
            ui.spot(r, 13.0, &n.title, Act::Note(n.id));
            if let Some((key, label)) = n.actions.iter().find(|a| a.0 != "default") {
                let w = (ui.measure(label, 12.5, 600) + 24.0).min(120.0);
                ui.button(r.cut_right(w).center(w, 28.0), None, label, Kind::Normal, Act::Answer(n.id, key.clone()));
                r.cut_right(8.0);
            }
            note_icon(ui, n, r.cut_left(44.0).center(24.0, 24.0));
            let ago = if st.now - n.when < 60 { tr("now").to_string() } else { i18n::span(st.now - n.when) };
            let mut top = rect(r.x, r.y + 5.0, r.w, 19.0);
            let w = ui.measure(&ago, 11.5, 400) + 2.0;
            ui.right(&ago, top.cut_right(w), 11.5, 400, c.faint);
            top.cut_right(8.0);
            ui.text(if n.title.is_empty() { &n.app } else { &n.title }, top, 13.0, 600, c.text);
            ui.text(if n.body.is_empty() { &n.app } else { &n.body }, rect(r.x, r.y + 25.0, r.w, 17.0), 12.0, 400, c.dim);
        }
    });
}
fn agenda(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut head = a.cut_top(30.0);
    ui.icon_button(head.cut_right(30.0), g::FORWARD, tr("Next"), Act::Page(1));
    ui.icon_button(head.cut_right(30.0), g::BACK, tr("Previous"), Act::Page(-1));
    ui.text(&i18n::capital(&i18n::month_year(st.day)), head, 14.0, 600, c.text);
    let first = st.day.week_start(st.cfg.general.week_starts_monday);
    for (i, r) in a.cut_top(62.0).columns(7, 0.0).into_iter().enumerate() {
        let d = first.add(i as i64);
        ui.center(&i18n::capital(i18n::weekday_short(d.weekday())), rect(r.x, r.y, r.w, 20.0), 11.5, 400, c.dim);
        let q = rect(r.cx() - 18.0, r.y + 21.0, 36.0, 34.0);
        let chosen = d == st.day;
        if chosen {
            ui.canvas.fill(q, 12.0, c.accent);
        } else if d == st.today() {
            ui.canvas.outline(q, 12.0, 1.5, c.accent);
        }
        let ink = if chosen { c.on_accent } else { c.text };
        ui.center(&d.d.to_string(), rect(q.x, q.y, q.w, 30.0), 13.0, 600, ink);
        if st.events.iter().any(|e| Date::of(e.start) == d) {
            ui.canvas.fill(rect(q.cx() - 2.0, q.bottom() - 7.0, 4.0, 4.0), 2.0, if chosen { c.on_accent } else { c.accent });
        }
        ui.spot(q, 12.0, &i18n::long_date(d), Act::Day(d));
    }
    for (i, e) in events_of(st) {
        let mut r = a.cut_top(40.0).inset(0.0, 2.0);
        ui.card(r, 12.0);
        ui.canvas.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, c.accent);
        r.cut_left(18.0);
        ui.close(r.cut_right(32.0), tr("Delete"), Act::DeleteEvent(i));
        let at = date::clock(date::minutes(e.start), st.h24());
        let w = ui.measure(&at, 12.5, 600) + 12.0;
        ui.text(&at, r.cut_left(w), 12.5, 600, c.dim);
        ui.text(&e.title, r, 13.0, 400, c.text);
    }
    a.cut_top(4.0);
    let hint = if st.day == st.today() { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(36.0), Field::Event, hint, Some(g::PLUS), 13.0);
}

fn quick_height(st: &State) -> f32 {
    let sound = st.sound.as_ref();
    let mut y = 32.0 + 62.0 + 12.0 + 66.0 + 12.0 + 36.0;
    y += if sound.is_some() { 48.0 } else { 0.0 };
    y += if st.light.is_some() { 48.0 } else { 0.0 };
    y += sound.map_or(0.0, |s| if s.devices.len() > 1 { 28.0 + s.devices.len().min(5) as f32 * 36.0 + 12.0 } else { 0.0 });
    y += if sound.is_some_and(|s| s.clock.is_some()) { 28.0 + 36.0 + 14.0 } else { 0.0 };
    y
}
fn quick(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let row = a.cut_top(62.0).columns(2, 8.0);
    let name = [&st.net_name, &st.net.name].into_iter().find(|n| !n.is_empty()).map_or(tr("Not connected"), |n| n);
    wide(ui, row[0], if st.net.wireless { g::WIFI } else { g::WIRED }, if st.net.wireless { tr("Wi-Fi") } else { tr("Network") }, name, st.net.online, Act::Network);
    let device = st.sound.as_ref().map(|s| s.devices.iter().find(|d| d.used).map_or(tr("No output"), |d| d.name.as_str()));
    let on = st.sound.as_ref().is_some_and(|s| !s.muted);
    wide(ui, row[1], volume_glyph(st), tr("Sound"), device.unwrap_or(tr("Not available")), on, if st.sound.is_some() { Act::Mute } else { Act::None });
    a.cut_top(12.0);
    if let Some(l) = &st.light {
        ui.slider(a.cut_top(38.0), l.level, g::SUN, tr("Brightness"), Slide::Brightness);
        a.cut_top(10.0);
    }
    if let Some(s) = &st.sound {
        ui.slider(a.cut_top(38.0), if s.muted { 0.0 } else { s.volume }, volume_glyph(st), tr("Volume"), Slide::Volume);
        a.cut_top(10.0);
    }
    let mic = st.sound.as_ref().is_some_and(|s| s.mic_muted);
    let focus = st.timer.focus && st.timer_left().is_some();
    let small = [
        (g::BELL, tr("Quiet"), st.cfg.alerts.do_not_disturb, Act::Quiet),
        (g::TARGET, tr("Focus"), focus, if focus { Act::StopTimer } else { Act::Focus }),
        (g::MOON, tr("Dark"), st.dark(), Act::Dark),
        (g::MIC, if mic { tr("Unmute") } else { tr("Mute") }, mic, if st.sound.is_some() { Act::MuteMic } else { Act::None }),
    ];
    for ((glyph, label, on, act), r) in small.into_iter().zip(a.cut_top(66.0).columns(4, 8.0)) {
        ui.canvas.fill(r, 15.0, if on { c.accent } else { c.card });
        ui.glyph(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 18.0, if on { c.on_accent } else { c.text });
        ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), 11.0, 400, if on { c.on_accent } else { c.dim });
        ui.spot(r, 15.0, label, act);
    }
    if let Some(s) = &st.sound {
        if s.devices.len() > 1 {
            a.cut_top(6.0);
            ui.text(tr("Play through"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            for d in s.devices.iter().take(5) {
                let mut r = a.cut_top(36.0);
                ui.spot(r.inset(0.0, 1.0), 11.0, &d.name, Act::Device(d.id));
                let dot = r.cut_left(34.0).center(16.0, 16.0);
                ui.canvas.outline(dot, 8.0, 1.5, if d.used { c.accent } else { c.faint });
                if d.used {
                    ui.canvas.fill(dot.center(8.0, 8.0), 4.0, c.accent);
                }
                ui.text(&d.name, r, 13.0, if d.used { 600 } else { 400 }, c.text);
            }
            a.cut_top(6.0);
        }
        if let Some(clock) = s.clock {
            let mut head = a.cut_top(28.0).inset(4.0, 0.0);
            let now = format!("{} · {:.1} ms · {:.1} kHz", clock.quantum, clock.latency(), clock.rate as f32 / 1000.0);
            let w = ui.measure(&now, 12.0, 400) + 2.0;
            ui.right(&now, head.cut_right(w), 12.0, 400, c.dim);
            ui.text(tr("Audio buffer"), head, 12.5, 600, c.dim);
            let line = a.cut_top(36.0);
            ui.canvas.fill(line, 13.0, c.well);
            let choices = std::iter::once(0).chain(BUFFERS);
            for (n, r) in choices.zip(line.inset(3.0, 3.0).columns(BUFFERS.len() + 1, 2.0)) {
                let on = if n == 0 { !clock.fixed } else { clock.fixed && clock.quantum == n };
                if on {
                    ui.canvas.fill(r, 10.0, c.raised);
                }
                let label = if n == 0 { tr("Auto").to_string() } else { n.to_string() };
                ui.center(&label, r, 12.0, 600, if on { c.text } else { c.dim });
                ui.spot(r, 10.0, &label, Act::Buffer(n));
            }
            a.cut_top(14.0);
        }
    }
    let mut foot = a.cut_bottom(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    let words = match &st.battery {
        Some(b) => format!("{} · {}", percent(b.percent as f32 / 100.0), if b.charging { tr("Plugged in") } else { tr("On battery") }),
        None => i18n::capital(&i18n::long_date(st.today())),
    };
    ui.text(&words, foot.inset(4.0, 0.0), 12.5, 400, c.dim);
}
fn wide(ui: &mut Ui, r: Rect, glyph: &'static str, title: &str, sub: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.canvas.fill(r, 17.0, if on { c.accent.alpha(0.24) } else { c.card });
    ui.spot(r, 17.0, &format!("{title}: {sub}"), act);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.canvas.fill(i, 18.0, if on { c.accent } else { c.track });
    ui.glyph(glyph, i, 18.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
}

// ---- Menus ----

pub struct MenuLine {
    glyph: Option<&'static str>,
    label: String,
    act: Act,
    enabled: bool,
    line: bool,
    depth: usize,
}
impl MenuLine {
    fn new(glyph: Option<&'static str>, label: &str, act: Act) -> MenuLine {
        MenuLine { glyph, label: label.into(), act, enabled: true, line: false, depth: 0 }
    }
    fn separator() -> MenuLine {
        MenuLine { line: true, ..MenuLine::new(None, "", Act::None) }
    }
    fn height(&self) -> f32 {
        if self.line {
            9.0
        } else {
            LINE
        }
    }
}

pub fn menu(st: &State, m: &Menu) -> Vec<MenuLine> {
    let line = MenuLine::new;
    match m {
        Menu::Power => SESSION.iter().map(|(l, gl, s)| line(Some(gl), tr(l), Act::Session(*s))).collect(),
        Menu::App(id) => {
            let task = st.tasks.iter().find(|t| t.id == *id);
            let windows: Vec<&Win> = task.iter().flat_map(|t| t.windows.iter().filter_map(|w| st.window(*w))).collect();
            let mut out: Vec<MenuLine> = windows.iter().take(12).map(|w| line(Some(g::WINDOW), if w.title.is_empty() { &w.app } else { &w.title }, Act::Window(w.id))).collect();
            if !out.is_empty() {
                out.push(MenuLine::separator());
            }
            if st.app(id).is_some() {
                out.push(line(Some(g::PLUS), if windows.is_empty() { tr("Open") } else { tr("New window") }, Act::Launch(id.clone())));
                let pinned = task.is_some_and(|t| t.pinned);
                out.push(line(Some(g::PIN), if pinned { tr("Unpin from the bar") } else { tr("Pin to the bar") }, Act::Pin(id.clone())));
            }
            if !windows.is_empty() {
                out.push(line(Some(g::CLOSE), if windows.len() > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseWindows(id.clone())));
            }
            out
        }
        Menu::StartApp(id) => {
            let bar = st.pins().contains(id);
            let start = pinned(st).contains(id);
            vec![
                line(Some(g::PLUS), tr("Open"), Act::Launch(id.clone())),
                line(Some(g::PIN), if start { tr("Unpin from Start") } else { tr("Pin to Start") }, Act::PinStart(id.clone())),
                line(Some(g::PIN), if bar { tr("Unpin from the bar") } else { tr("Pin to the bar") }, Act::Pin(id.clone())),
            ]
        }
        Menu::Tray(key) => st
            .tray_menu
            .iter()
            .map(|e| {
                let glyph = if e.on == Some(true) { Some(g::CHECK) } else { None };
                MenuLine { enabled: e.enabled, line: e.line, depth: e.depth, ..line(glyph, &e.label, Act::TrayChoose(key.clone(), e.id)) }
            })
            .collect(),
    }
}
fn draw_menu(ui: &mut Ui, m: &Menu, a: Rect) {
    let c = ui.c;
    let lines = menu(ui.st, m);
    let height = lines.iter().map(MenuLine::height).sum();
    ui.list(a, height, |ui, mut a| {
        for l in &lines {
            let mut r = a.cut_top(l.height());
            if l.line {
                ui.canvas.fill(r.center(r.w - 16.0, 1.0), 0.0, c.line);
                continue;
            }
            if l.enabled {
                ui.spot(r, 12.0, &l.label, l.act.clone());
            }
            r.cut_left(10.0 + l.depth as f32 * 14.0);
            let lead = r.cut_left(18.0);
            if let Some(gl) = l.glyph {
                ui.glyph(gl, lead, 16.0, c.dim);
            }
            r.cut_left(10.0);
            r.cut_right(8.0);
            ui.text(&l.label, r, 13.0, 400, if l.enabled { c.text } else { c.faint });
        }
    });
}

/// A finished panel: its picture and its spots, both starting at zero.
pub fn paint(st: &State, p: &mut Painter, w: &What, size: (f32, f32), k: f32, look: (Option<(f32, f32)>, Option<usize>, f32)) -> Option<(Rc<resvg::tiny_skia::Pixmap>, Out)> {
    let mut ui = Ui::new(st, p, Canvas::new(size.0, size.1, k)?);
    (ui.pointer, ui.focus, ui.scroll) = look;
    let r = rect(0.0, 0.0, size.0, size.1);
    glass(&mut ui.canvas, st, r, radius(w));
    panel(&mut ui, w, r);
    Some((Rc::new(ui.canvas.pic), ui.out))
}
