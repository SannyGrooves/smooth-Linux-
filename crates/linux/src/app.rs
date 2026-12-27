//! The program on a Wayland compositor: a bar on every screen, one panel at a time, and the loop that keeps them current.
use crate::bus::{Bus, Event};
use crate::draw::{Canvas, Painter};
use crate::keys::{nearest, Dir};
use crate::sound::{Ask, Sound};
use crate::state::*;
use crate::tops::{Top, Tops};
use crate::ui::{Out, Ui};
use crate::{apps, icons, ipc, sound, sys, views};
use resvg::tiny_skia::Pixmap;
use smithay_client_toolkit::background_effect::{BackgroundEffectHandler, BackgroundEffectState};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::channel::{channel, Event as Sent, Sender};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{wl_keyboard::WlKeyboard, wl_output, wl_output::WlOutput, wl_pointer::WlPointer, wl_seat::WlSeat, wl_shm, wl_surface::WlSurface};
use smithay_client_toolkit::reexports::client::{Connection, Proxy, QueueHandle};
use smithay_client_toolkit::reexports::protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::Capability as Effect;
use smithay_client_toolkit::reexports::protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};
use smithay_client_toolkit::reexports::protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers};
use smithay_client_toolkit::seat::pointer::{CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use smooth_core::config::{Config, Edge, Island, MotionSpeed, MotionStyle};
use smooth_core::edit::{Move, TextBox};
use smooth_core::i18n::tr;
use smooth_core::{color::Color, rect, Rect};
use smooth_motion::{Animated, Motion, Speed, Style};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What the bar keeps free of windows, in units.
const ZONE: f32 = views::ISLAND + views::EDGE + 4.0;
/// A panel comes from this far below its place.
const SLIDE: f32 = 8.0;
/// Room for swinging a little too far.
const OVER: f32 = 3.0;
/// The size of a cover before it is made to fit.
const COVER: u32 = 256;

pub enum Msg {
    Sound(Option<Sound>, bool),
    Picture(icons::Key, Option<Pixmap>),
    Bus(Event),
    Command(&'static str),
    Apps(Vec<apps::App>),
    Cover(String, Option<Pixmap>),
    Wall(Option<Color>),
}

pub struct Bar {
    pub output: WlOutput,
    pub name: Option<String>,
    layer: LayerSurface,
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    /// As wide as the compositor says. 0 until it has said something.
    w: i32,
    scale: i32,
    pub dirty: bool,
    /// The last picture has not been on the screen yet.
    waiting: bool,
    pub row: Vec<(Island, Rect)>,
    pub out: Out,
    pill: Animated,
}

pub struct Panel {
    pub what: What,
    /// The menu of an app in Start goes back to Start.
    pub back: Option<What>,
    output: WlOutput,
    layer: LayerSurface,
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    /// Takes the clicks beside the panel.
    catcher: Option<(LayerSurface, Option<WpViewport>)>,
    /// The middle it stands over, and how far above the bar, in units.
    x: f32,
    lift: f32,
    /// Its left edge.
    left: f32,
    pub size: (f32, f32),
    scale: i32,
    ready: bool,
    pic: Option<Rc<Pixmap>>,
    pub out: Out,
    pub scroll: f32,
    pub focus: Option<usize>,
    /// 0 is gone and 1 is open.
    open: Animated,
    closing: bool,
    pub dirty: bool,
    waiting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Over {
    Nothing,
    Bar(usize),
    Panel,
    Beside,
}

pub struct Shell {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    compositor: CompositorState,
    layers: LayerShell,
    shm: Shm,
    pool: SlotPool,
    effects: BackgroundEffectState,
    viewporter: Option<WpViewporter>,
    qh: QueueHandle<Shell>,
    conn: Connection,
    looper: LoopHandle<'static, Shell>,

    pub seat: Option<WlSeat>,
    keyboard: Option<WlKeyboard>,
    pointer: Option<ThemedPointer>,
    mods: Modifiers,
    pub over: Over,
    /// Where the pointer is on that surface, in units.
    pub at: (f32, f32),
    /// The place the button went down on.
    pressed: Option<Act>,

    pub st: State,
    painter: Painter,
    pub bars: Vec<Bar>,
    pub panel: Option<Panel>,
    pub tops: Vec<Top>,
    pub top_id: u32,

    pub bus: Bus,
    pub sound: mpsc::Sender<Ask>,
    icons: mpsc::Sender<icons::Key>,
    pub send: Sender<Msg>,
    meter: sys::Meter,
    stats_at: Instant,
    slow_at: Instant,
    pub quit: bool,
}

pub fn motion(st: &State) -> Motion {
    Motion {
        style: if st.cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
        speed: match st.cfg.look.speed {
            MotionSpeed::Normal => Speed::Normal,
            MotionSpeed::Relaxed => Speed::Relaxed,
            MotionSpeed::Snappy => Speed::Snappy,
        },
        reduced: false,
    }
}
fn xdg(name: &str, fallback: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| apps::home().join(fallback))
}
/// The settings and the file that changes go to. What the system says counts until there is a file of the user's own.
pub fn settings() -> (Config, PathBuf) {
    let own = xdg("XDG_CONFIG_HOME", ".config").join("smooth/config.toml");
    let system = Path::new("/etc/xdg/smooth/config.toml");
    (Config::load(if own.exists() { &own } else { system }), own)
}
pub fn data() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("smooth")
}

pub fn run(try_only: bool) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland compositor: {e}"))?;
    let (send, received) = channel::<Msg>();
    // Before anything is taken over: a second copy must not disturb the first one.
    let tell = send.clone();
    let listening = ipc::listen(move |c| drop(tell.send(Msg::Command(c))));
    if !try_only {
        listening?;
    }

    let (globals, queue) = registry_queue_init::<Shell>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let missing = |what: &str| format!("this compositor does not offer {what}, which Smooth needs. labwc, Sway, Hyprland, niri and KDE Plasma do; GNOME does not");
    let compositor = CompositorState::bind(&globals, &qh).map_err(|_| missing("wl_compositor"))?;
    let layers = LayerShell::bind(&globals, &qh).map_err(|_| missing("wlr-layer-shell"))?;
    let shm = Shm::bind(&globals, &qh).map_err(|_| missing("wl_shm"))?;
    if globals.bind::<ZwlrForeignToplevelManagerV1, _, _>(&qh, 1..=3, Tops).is_err() {
        eprintln!("smooth: this compositor does not say which windows are open, so the bar shows only pinned apps");
    }
    let mut events: EventLoop<Shell> = EventLoop::try_new().map_err(|e| e.to_string())?;
    WaylandSource::new(conn.clone(), queue).insert(events.handle()).map_err(|e| e.to_string())?;
    events
        .handle()
        .insert_source(received, |m, _, app| {
            if let Sent::Msg(m) = m {
                app.receive(m);
            }
        })
        .map_err(|e| e.to_string())?;

    let (cfg, file) = settings();
    let reads_notes = cfg.home.notifications || cfg.alerts.in_pill;
    let st = State::new(cfg, file, data());
    let tell = send.clone();
    let bus = Bus::new(move |e| drop(tell.send(Msg::Bus(e))), try_only, reads_notes);
    let tell = send.clone();
    let sound = sound::worker(move |s, t| drop(tell.send(Msg::Sound(s, t))));
    let tell = send.clone();
    let icons = icons::worker(icons::theme(), move |k, p| drop(tell.send(Msg::Picture(k, p))));

    let mut app = Shell {
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        layers,
        pool: SlotPool::new(1920 * 60 * 4, &shm).map_err(|e| e.to_string())?,
        shm,
        effects: BackgroundEffectState::new(&globals, &qh),
        viewporter: globals.bind(&qh, 1..=1, Quiet).ok(),
        qh,
        conn,
        looper: events.handle(),
        seat: None,
        keyboard: None,
        pointer: None,
        mods: Modifiers::default(),
        over: Over::Nothing,
        at: (0.0, 0.0),
        pressed: None,
        painter: Painter::new(&st.cfg.look.font)?,
        st,
        bars: vec![],
        panel: None,
        tops: vec![],
        top_id: 0,
        bus,
        sound,
        icons,
        send,
        meter: sys::Meter::default(),
        stats_at: Instant::now(),
        slow_at: Instant::now(),
        quit: false,
    };
    app.tidy();
    app.find_apps();
    app.read_wallpaper();
    app.ask(Ask::Read);
    while !app.quit {
        app.tick();
        app.paint();
        let wait = app.next();
        if let Err(e) = events.dispatch(wait, &mut app) {
            // The compositor ended, which is how every session ends.
            eprintln!("smooth: {e}");
            break;
        }
    }
    if let Some(p) = ipc::path().filter(|_| !try_only) {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

// ---- What happens by itself ----

impl Shell {
    fn receive(&mut self, m: Msg) {
        match m {
            Msg::Sound(s, tell) => {
                if tell {
                    let mic = self.st.sound.as_ref().map(|s| s.mic_muted) != s.as_ref().map(|s| s.mic_muted);
                    if s.is_some() {
                        self.st.flash(if mic { Flash::Mic } else { Flash::Volume }, 1.6);
                    }
                } else if self.st.sound == s {
                    return;
                }
                self.st.sound = s;
            }
            Msg::Picture(key, p) => {
                if p.is_none() {
                    return;
                }
                self.st.pictures.insert(key, p.map(Rc::new));
            }
            Msg::Bus(e) => return self.heard(e),
            Msg::Command(c) => return self.command(c),
            Msg::Apps(all) => {
                if self.st.apps == all {
                    return;
                }
                self.st.apps = all;
                self.st.arrange();
                self.st.find();
            }
            Msg::Cover(which, p) => {
                if self.st.track.as_ref().is_some_and(|t| t.cover == which) {
                    self.st.cover = p.map(Rc::new);
                }
            }
            Msg::Wall(c) => {
                self.st.wall = c;
                self.st.restyle();
            }
        }
        self.touch();
    }
    fn heard(&mut self, e: Event) {
        match e {
            Event::Track(t) => {
                let cover = |t: &Option<crate::bus::Track>| t.as_ref().map(|t| t.cover.clone()).unwrap_or_default();
                let new = cover(&t);
                if new != cover(&self.st.track) {
                    self.st.cover = None;
                    self.read_cover(new);
                }
                self.st.track = t;
            }
            Event::Note(n) => self.st.note(n),
            Event::NoteGone(id) => self.st.forget_note(id),
            Event::Tray(items) => self.st.tray = items,
            Event::Menu(key, entries) => {
                self.st.tray_menu = entries;
                let what = What::Menu(Menu::Tray(key));
                if self.st.tray_menu.is_empty() {
                    if self.panel.as_ref().is_some_and(|p| p.what == what) {
                        self.close();
                    }
                } else if self.panel.as_ref().is_none_or(|p| p.what != what) {
                    self.open(what);
                }
            }
            Event::Network(name) => {
                self.st.net_name = name;
                self.st.net = sys::net();
            }
        }
        self.touch();
    }
    /// Everything is drawn again with the next picture.
    pub fn touch(&mut self) {
        self.bars.iter_mut().for_each(|b| b.dirty = true);
        if let Some(p) = &mut self.panel {
            p.dirty = true;
        }
    }
    pub fn ask(&self, a: Ask) {
        let _ = self.sound.send(a);
    }
    pub fn find_apps(&self) {
        let send = self.send.clone();
        std::thread::spawn(move || drop(send.send(Msg::Apps(apps::list(&apps::data_dirs(), &desktop_languages())))));
    }
    fn read_wallpaper(&self) {
        let Some(file) = std::env::var_os("SMOOTH_WALLPAPER").map(PathBuf::from) else { return };
        let send = self.send.clone();
        std::thread::spawn(move || {
            let small = icons::load(&file, 64).and_then(|p| smooth_core::color::accent(p.data()));
            drop(send.send(Msg::Wall(small)));
        });
    }
    /// Only covers that lie on this computer. Fetching one would tell a stranger what is being played.
    fn read_cover(&self, which: String) {
        let Some(path) = which.strip_prefix("file://").map(|p| PathBuf::from(unescape(p))) else { return };
        let send = self.send.clone();
        std::thread::spawn(move || drop(send.send(Msg::Cover(which, icons::load(&path, COVER)))));
    }
    /// To-dos ticked off before today have done their duty.
    fn tidy(&mut self) {
        let (today, now) = (self.st.today(), self.st.now);
        self.st.todos.retain(|t| !(t.done && t.day < today));
        self.st.events.retain(|e| e.start > now - 90 * smooth_core::date::DAY);
    }
    pub fn windows_changed(&mut self) {
        let outputs = &self.outputs;
        let name = |o: &WlOutput| outputs.info(o).and_then(|i| i.name);
        let list = self.tops.iter().filter(|t| t.known).map(|t| Win {
            id: t.id,
            app: t.now.app.clone(),
            title: t.now.title.clone(),
            active: t.now.active,
            minimised: t.now.minimised,
            outputs: t.now.outputs.iter().filter_map(name).collect(),
        });
        self.st.wins = list.collect();
        self.st.arrange();
        self.touch();
    }

    fn shows_stats(&self) -> bool {
        self.bars.iter().any(|b| b.row.iter().any(|r| matches!(r.0, Island::Cpu | Island::Memory | Island::Network | Island::Disk)))
    }
    fn tick(&mut self) {
        let (now, before) = (sys::local_now(), self.st.now);
        self.st.now = now;
        if now / 60 != before / 60 || now < before {
            if now / smooth_core::date::DAY != before / smooth_core::date::DAY {
                if self.st.day == smooth_core::date::Date::of(before) {
                    self.st.day = self.st.today();
                }
                self.tidy();
            }
            if let Some(e) = self.st.events.iter().find(|e| e.start / 60 == now / 60 && before < e.start) {
                self.st.flash = Some((Flash::Words(e.title.clone()), Instant::now() + Duration::from_secs(20)));
            }
            self.touch();
        }
        if now != before {
            if self.st.timer.total > 0 && !self.st.timer.paused {
                if self.st.timer_left().is_none() {
                    let words = if self.st.timer.focus { tr("Focus is over") } else { tr("Time is up") };
                    self.st.stop_timer();
                    self.st.flash(Flash::Words(words.into()), 12.0);
                }
                self.touch();
            } else if self.plays_in_view() {
                self.touch();
            }
        }
        let t = Instant::now();
        if t >= self.stats_at && self.shows_stats() {
            self.meter.read();
            self.st.stats = self.meter.stats.clone();
            self.stats_at = t + Duration::from_secs(2);
            self.bars.iter_mut().for_each(|b| b.dirty = true);
        }
        if t >= self.slow_at {
            let power = Path::new("/sys/class/power_supply");
            let new = (sys::battery(power), sys::backlight(Path::new("/sys/class/backlight")), sys::net());
            if (&new.0, &new.1, &new.2) != (&self.st.battery, &self.st.light, &self.st.net) {
                (self.st.battery, self.st.light, self.st.net) = new;
                self.touch();
            }
            self.slow_at = t + Duration::from_secs(10);
        }
        if let Some((f, _)) = self.st.flash.clone().filter(|f| t >= f.1) {
            self.st.flash = None;
            if let Flash::Note(id) = f {
                // One that asked not to be kept.
                if self.st.notes.iter().any(|n| n.id == id && n.fleeting) {
                    self.st.forget_note(id);
                    self.bus.answer(id, None);
                }
            }
            self.touch();
        }
    }
    fn plays_in_view(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.what == What::Home) && self.st.track.as_ref().is_some_and(|t| t.playing && t.length > 0.0)
    }
    /// When something has to happen, if nothing else does before.
    fn next(&self) -> Option<Duration> {
        let t = Instant::now();
        let mut wait = Duration::from_secs((60 - self.st.now.rem_euclid(60)) as u64);
        let mut by = |d: Duration| wait = wait.min(d);
        by(self.slow_at.saturating_duration_since(t));
        if self.shows_stats() {
            by(self.stats_at.saturating_duration_since(t));
        }
        if self.st.timer.total > 0 && !self.st.timer.paused || self.plays_in_view() {
            by(Duration::from_millis(1000 - (sys::utc_now().rem_euclid(1000)) as u64));
        }
        if let Some((_, until)) = &self.st.flash {
            by(until.saturating_duration_since(t));
        }
        Some(wait + Duration::from_millis(2))
    }
}

/// `%20` and the like, in the address of a file.
pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- Surfaces ----

impl Shell {
    fn factor(&self) -> f32 {
        self.st.cfg.general.size.factor()
    }
    fn on_top(&self) -> bool {
        self.st.cfg.bar.edge == Edge::Top
    }
    /// A bar for each screen that should have one and has none.
    pub fn make_bars(&mut self) {
        let all: Vec<WlOutput> = self.outputs.outputs().collect();
        let wanted = if self.st.cfg.bar.all_screens { all.len() } else { 1 };
        self.bars.retain(|b| all.contains(&b.output));
        let f = self.factor();
        for output in all {
            if self.bars.len() >= wanted || self.bars.iter().any(|b| b.output == output) {
                continue;
            }
            let info = self.outputs.info(&output);
            let surface = self.compositor.create_surface(&self.qh);
            let effect = self.effects.get_background_effect(&surface, &self.qh).ok();
            let layer = self.layers.create_layer_surface(&self.qh, surface, Layer::Top, Some("smooth"), Some(&output));
            let edge = if self.on_top() { Anchor::TOP } else { Anchor::BOTTOM };
            layer.set_anchor(edge | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, (views::BAR * f).ceil() as u32);
            layer.set_exclusive_zone(if self.st.cfg.bar.reserve_space { (ZONE * f).round() as i32 } else { 0 });
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();
            let scale = info.as_ref().map_or(1, |i| i.scale_factor.max(1));
            let name = info.and_then(|i| i.name);
            self.bars.push(Bar { output, name, layer, effect, w: 0, scale, dirty: false, waiting: false, row: vec![], out: Out::default(), pill: Animated::new(0.0) });
        }
    }
    /// The screen that the user is at.
    fn here(&self) -> Option<usize> {
        if let Over::Bar(i) = self.over {
            return Some(i);
        }
        let active = self.st.wins.iter().find(|w| w.active).and_then(|w| w.outputs.first());
        let at = active.and_then(|n| self.bars.iter().position(|b| b.name.as_ref() == Some(n)));
        at.or((!self.bars.is_empty()).then_some(0))
    }
    /// The size of a screen in units, without the bar.
    fn room(&self, output: &WlOutput) -> (f32, f32) {
        let f = self.factor();
        let size = self
            .outputs
            .info(output)
            .and_then(|i| i.logical_size.or_else(|| i.modes.iter().find(|m| m.current).map(|m| (m.dimensions.0 / i.scale_factor.max(1), m.dimensions.1 / i.scale_factor.max(1)))));
        let (w, h) = size.unwrap_or((1280, 720));
        (w as f32 / f, h as f32 / f - ZONE)
    }
    fn measure(&mut self, w: &What, room: (f32, f32)) -> (f32, f32) {
        let Some(c) = Canvas::new(1.0, 1.0, 1.0) else { return (300.0, 300.0) };
        views::size(&mut Ui::new(&self.st, &mut self.painter, c), w, (room.0, room.1 - SLIDE))
    }

    pub fn open(&mut self, what: What) {
        let Some(bar) = self.here().and_then(|i| self.bars.get(i)) else { return };
        let old = self.panel.as_ref().filter(|p| !p.closing && self.over == Over::Panel);
        // A menu opens where the click was: over the bar, or over the panel.
        let (output, x, lift, back) = match (old, &what) {
            (Some(p), What::Menu(m)) => {
                (p.output.clone(), p.left + self.at.0, (if self.on_top() { self.at.1 } else { p.size.1 - self.at.1 }).max(0.0), matches!(m, Menu::StartApp(_)).then(|| p.what.clone()))
            }
            _ => {
                let island = match &what {
                    What::Start => Island::Apps,
                    What::Home => Island::Pill,
                    What::Quick | What::Menu(Menu::Power) => Island::Status,
                    What::Menu(Menu::Tray(_)) => Island::Tray,
                    What::Menu(_) => Island::Apps,
                };
                let clicked = matches!((&what, self.over), (What::Menu(_), Over::Bar(_))).then_some(self.at.0);
                let x = clicked.or(bar.row.iter().find(|r| r.0 == island).map(|r| r.1.cx())).unwrap_or(bar.w as f32 / 2.0 / self.factor());
                (bar.output.clone(), x, 0.0, None)
            }
        };
        self.drop_panel();
        self.st.field = (what == What::Start).then_some(Field::Search);
        if what == What::Start {
            self.st.drafts.remove(&Field::Search);
            self.st.find();
            self.find_apps();
        }
        if what == What::Home {
            self.st.day = self.st.today();
        }
        if what == What::Quick {
            self.ask(Ask::Read);
        }

        let room = self.room(&output);
        let scale = self.outputs.info(&output).map_or(1, |i| i.scale_factor.max(1));
        let catcher = self.catch(&output);
        let surface = self.compositor.create_surface(&self.qh);
        let effect = self.effects.get_background_effect(&surface, &self.qh).ok();
        let layer = self.layers.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("smooth-panel"), Some(&output));
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.set_anchor(Anchor::LEFT | if self.on_top() { Anchor::TOP } else { Anchor::BOTTOM });
        let size = self.measure(&what, room);
        let mut open = Animated::new(0.0);
        open.go(Instant::now(), 1.0, motion(&self.st).panel());
        self.panel = Some(Panel {
            what,
            back,
            output,
            layer,
            effect,
            catcher: Some(catcher),
            x,
            lift,
            left: 0.0,
            size,
            scale,
            ready: false,
            pic: None,
            out: Out::default(),
            scroll: 0.0,
            focus: None,
            open,
            closing: false,
            dirty: true,
            waiting: false,
        });
        self.place(room);
        self.touch();
    }
    /// Tells the compositor where the panel goes.
    fn place(&mut self, room: (f32, f32)) {
        let (f, top, away) = (self.factor(), self.on_top(), if self.st.cfg.bar.reserve_space { 0.0 } else { ZONE });
        let Some(p) = &mut self.panel else { return };
        p.left = (p.x - p.size.0 / 2.0).clamp(8.0, (room.0 - p.size.0 - 8.0).max(8.0)).round();
        let lift = p.lift.min((room.1 - p.size.1 - SLIDE - OVER).max(0.0));
        p.layer.set_size((p.size.0 * f).ceil() as u32, ((p.size.1 + SLIDE + OVER) * f).ceil() as u32);
        let (left, edge) = ((p.left * f).round() as i32, ((lift + away) * f).round() as i32);
        p.layer.set_margin(if top { edge } else { 0 }, 0, if top { 0 } else { edge }, left);
        p.layer.commit();
    }
    fn catch(&mut self, output: &WlOutput) -> (LayerSurface, Option<WpViewport>) {
        let surface = self.compositor.create_surface(&self.qh);
        let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(&surface, &self.qh, Quiet));
        let layer = self.layers.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("smooth-catcher"), Some(output));
        layer.set_anchor(Anchor::all());
        if !self.st.cfg.bar.reserve_space {
            let m = (ZONE * self.factor()).round() as i32;
            layer.set_margin(if self.on_top() { m } else { 0 }, 0, if self.on_top() { 0 } else { m }, 0);
        }
        layer.commit();
        (layer, viewport)
    }
    /// The panel fades. Clicks and keys go back to the windows at once.
    pub fn close(&mut self) {
        self.st.field = None;
        let spring = motion(&self.st).retreat();
        let Some(p) = &mut self.panel else { return };
        if matches!(p.what, What::Menu(Menu::Tray(_))) {
            self.bus.tray_closed();
        }
        p.closing = true;
        p.catcher = None;
        p.open.go(Instant::now(), 0.0, spring);
        p.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        if !p.ready {
            self.panel = None;
        } else {
            // One picture has to go out for the fading to begin.
            p.waiting = false;
            p.dirty = true;
        }
        self.touch();
    }
    fn drop_panel(&mut self) {
        if let Some(p) = self.panel.take() {
            if matches!(p.what, What::Menu(Menu::Tray(_))) && !p.closing {
                self.bus.tray_closed();
            }
        }
        if self.over != Over::Nothing && !matches!(self.over, Over::Bar(_)) {
            self.over = Over::Nothing;
        }
    }
    pub fn is_open(&self, what: &What) -> bool {
        self.panel.as_ref().is_some_and(|p| !p.closing && p.what == *what)
    }

    // ---- Painting ----

    fn paint(&mut self) {
        for i in 0..self.bars.len() {
            let b = &self.bars[i];
            if b.w > 0 && b.dirty && !b.waiting {
                self.paint_bar(i);
            }
        }
        self.paint_panel();
        // What the views were missing is looked for now, and drawn when it comes.
        for key in self.st.wanted.take() {
            self.st.pictures.insert(key.clone(), None);
            let _ = self.icons.send(key);
        }
    }
    fn paint_bar(&mut self, i: usize) {
        let (f, now, spring) = (self.factor(), Instant::now(), motion(&self.st).follow());
        let bar = &mut self.bars[i];
        let k = bar.scale as f32 * f;
        let h = (views::BAR * f).ceil() as i32;
        let w = bar.w as f32 / f;
        let Some(canvas) = Canvas::new(w, h as f32 / f, k) else { return };
        let mut ui = Ui::new(&self.st, &mut self.painter, canvas);
        ui.pointer = (self.over == Over::Bar(i)).then_some(self.at);
        let want = views::pill_width(&mut ui);
        if bar.row.is_empty() {
            bar.pill.set(want);
        } else if bar.pill.target() != want {
            bar.pill.go(now, want, spring);
        }
        let still = bar.pill.settled(now);
        ui.pill = Some(if still { want } else { bar.pill.value(now).max(60.0) });
        let row = views::bar(&mut ui, w, bar.name.as_deref());
        bar.out = ui.out;
        let pic = ui.canvas.pic;
        if row != bar.row {
            let surface = bar.layer.wl_surface();
            if let Ok(region) = Region::new(&self.compositor) {
                for (_, r) in &row {
                    let r = r.scale(f);
                    region.add(r.x.floor() as i32, r.y.floor() as i32, r.w.ceil() as i32 + 1, r.h.ceil() as i32 + 1);
                }
                surface.set_input_region(Some(region.wl_region()));
            }
            if let Some(e) = &bar.effect {
                blur(&self.compositor, e, row.iter().map(|r| (r.1.scale(f), views::ISLAND / 2.0 * f)));
            }
            bar.row = row;
        }
        bar.dirty = !still;
        bar.waiting = true;
        let size = (bar.w * bar.scale, h * bar.scale);
        show(&mut self.pool, &self.qh, bar.layer.wl_surface(), &pic, size, bar.scale, (0, 1.0));
    }
    fn paint_panel(&mut self) {
        let Some(p) = &self.panel else { return };
        if !p.ready || p.waiting || !p.dirty {
            return;
        }
        let now = Instant::now();
        let (f, top) = (self.factor(), self.on_top());
        let (output, what, closing) = (p.output.clone(), p.what.clone(), p.closing);
        if closing && p.open.settled(now) {
            self.drop_panel();
            return;
        }
        // A closing panel fades as it was.
        if !closing {
            let room = self.room(&output);
            let size = self.measure(&what, room);
            if self.panel.as_ref().is_some_and(|p| p.size != size) {
                if let Some(p) = &mut self.panel {
                    p.size = size;
                }
                self.place(room);
            }
        }
        let Some(p) = &mut self.panel else { return };
        let k = p.scale as f32 * f;
        if !closing {
            let pointer = (self.over == Over::Panel).then_some(self.at);
            let Some((pic, out)) = views::paint(&self.st, &mut self.painter, &what, p.size, k, (pointer, p.focus, p.scroll)) else { return };
            p.scroll = p.scroll.clamp(0.0, out.scroll_max);
            (p.pic, p.out) = (Some(pic), out);
        }
        let Some(pic) = p.pic.clone() else { return };
        let still = p.open.settled(now);
        let v = if still { p.open.target() } else { p.open.value(now) };
        // Its place is at the end that is away from the bar.
        let gone = (1.0 - v) * SLIDE;
        let y = if top { SLIDE - gone } else { OVER + gone };
        let surface = p.layer.wl_surface();
        let body = rect(0.0, if top { SLIDE } else { OVER }, p.size.0, p.size.1).scale(f);
        if let Ok(region) = Region::new(&self.compositor) {
            if !closing {
                region.add(body.x as i32, body.y as i32, body.w.ceil() as i32, body.h.ceil() as i32);
            }
            surface.set_input_region(Some(region.wl_region()));
        }
        if let Some(e) = &p.effect {
            blur(&self.compositor, e, (!closing).then_some((body, views::radius(&what) * f)).into_iter());
        }
        p.dirty = !still || closing;
        p.waiting = true;
        let size = ((p.size.0 * f).ceil() as i32 * p.scale, ((p.size.1 + SLIDE + OVER) * f).ceil() as i32 * p.scale);
        show(&mut self.pool, &self.qh, surface, &pic, size, p.scale, ((y * k).round() as i32, v.clamp(0.0, 1.0)));
    }
}

/// Puts a picture on a surface: moved down by some rows, and more or less opaque.
fn show(pool: &mut SlotPool, qh: &QueueHandle<Shell>, surface: &WlSurface, pic: &Pixmap, size: (i32, i32), scale: i32, look: (i32, f32)) {
    let (buffer, to) = match pool.create_buffer(size.0, size.1, size.0 * 4, wl_shm::Format::Argb8888) {
        Ok(b) => b,
        Err(e) => return eprintln!("smooth: no memory for a picture: {e}"),
    };
    copy(pic, to, size.0 as usize, look);
    surface.set_buffer_scale(scale);
    surface.damage_buffer(0, 0, size.0, size.1);
    surface.frame(qh, FrameCallbackData(surface.clone()));
    if let Err(e) = buffer.attach_to(surface) {
        eprintln!("smooth: {e}");
    }
    surface.commit();
}
/// Red and blue change places on the way.
fn copy(pic: &Pixmap, to: &mut [u8], width: usize, (down, opacity): (i32, f32)) {
    let row = width * 4;
    let o = (opacity * 256.0).round() as u32;
    for (y, line) in to.chunks_exact_mut(row).enumerate() {
        let from = y as i32 - down;
        if from < 0 || from >= pic.height() as i32 {
            line.fill(0);
            continue;
        }
        let w = pic.width() as usize * 4;
        let source = &pic.data()[from as usize * w..][..w];
        for (a, b) in line.as_chunks_mut::<4>().0.iter_mut().zip(source.as_chunks::<4>().0) {
            let c = [b[2], b[1], b[0], b[3]];
            *a = if o == 256 { c } else { c.map(|v| ((v as u32 * o) >> 8) as u8) };
        }
        if w < row {
            line[w..].fill(0);
        }
    }
}
/// Asks for blur behind boxes with round corners. A region knows only boxes, so the corners are made of thin ones.
fn blur(compositor: &CompositorState, e: &ExtBackgroundEffectSurfaceV1, boxes: impl Iterator<Item = (Rect, f32)>) {
    let Ok(region) = Region::new(compositor) else { return };
    for (r, radius) in boxes {
        for (y, h, inset) in strips(r.h.round() as i32, radius) {
            region.add(r.x.round() as i32 + inset, r.y.round() as i32 + y, r.w.round() as i32 - 2 * inset, h);
        }
    }
    e.set_blur_region(Some(region.wl_region()));
}
/// The rows of a rounded box: where, how high, and how far from the sides.
fn strips(h: i32, radius: f32) -> Vec<(i32, i32, i32)> {
    let n = (radius.ceil() as i32).min(h / 2);
    let inset = |y: i32| (radius - (radius * radius - (radius - y as f32 - 0.5).powi(2)).max(0.0).sqrt()).round() as i32;
    let mut out: Vec<_> = (0..n).flat_map(|y| [(y, 1, inset(y)), (h - 1 - y, 1, inset(y))]).collect();
    out.push((n, h - 2 * n, 0));
    out
}

// ---- Pointer and keyboard ----

impl Shell {
    fn surface_is(&self, s: &WlSurface) -> Over {
        if let Some(i) = self.bars.iter().position(|b| b.layer.wl_surface() == s) {
            return Over::Bar(i);
        }
        match &self.panel {
            Some(p) if p.layer.wl_surface() == s => Over::Panel,
            Some(p) if p.catcher.as_ref().is_some_and(|c| c.0.wl_surface() == s) => Over::Beside,
            _ => Over::Nothing,
        }
    }
    fn out(&self) -> Option<&Out> {
        match self.over {
            Over::Bar(i) => self.bars.get(i).map(|b| &b.out),
            Over::Panel => self.panel.as_ref().filter(|p| !p.closing).map(|p| &p.out),
            _ => None,
        }
    }
    /// The last one that was drawn is the one on top.
    fn hovered(&self) -> Option<usize> {
        self.out()?.spots.iter().rposition(|s| s.r.contains(self.at.0, self.at.1))
    }
    fn move_to(&mut self, over: Over, position: (f64, f64)) {
        let before = (self.over, self.hovered());
        let f = self.factor() as f64;
        self.over = over;
        self.at = ((position.0 / f) as f32, (position.1 / f) as f32);
        if over == Over::Panel {
            self.at.1 -= if self.on_top() { SLIDE } else { OVER };
        }
        if before != (self.over, self.hovered()) {
            for o in [before.0, over] {
                match (o, &mut self.panel) {
                    (Over::Bar(i), _) => self.bars.get_mut(i).into_iter().for_each(|b| b.dirty = true),
                    (Over::Panel, Some(p)) => p.dirty = true,
                    _ => {}
                }
            }
        }
        if let Some(Act::Slide(s)) = self.pressed {
            self.slide(s);
        }
    }
    fn slide(&mut self, s: Slide) {
        let Some(r) = self.out().and_then(|o| o.spots.iter().find(|p| p.act == Act::Slide(s))).map(|p| p.r) else { return };
        // The thumb is as wide as the slider is high. A track has none.
        let thumb = if s == Slide::Track { 0.0 } else { r.h };
        self.slid(s, ((self.at.0 - r.x - thumb / 2.0) / (r.w - thumb).max(1.0)).clamp(0.0, 1.0));
    }
    fn button(&mut self, button: u32, down: bool) {
        // From linux/input-event-codes.h.
        const LEFT: u32 = 0x110;
        const RIGHT: u32 = 0x111;
        const MIDDLE: u32 = 0x112;
        if down && self.over == Over::Beside {
            return self.close();
        }
        let spot = self.hovered().and_then(|i| self.out()?.spots.get(i).cloned());
        let act = spot.as_ref().map(|s| s.act.clone()).unwrap_or_default();
        match (button, down) {
            (LEFT, true) => {
                self.pressed = Some(act.clone());
                if let Some(p) = &mut self.panel {
                    p.focus = None;
                }
                match act {
                    Act::Slide(s) => self.slide(s),
                    // Nothing to click there, but the panel is not what was meant.
                    Act::None if matches!(self.over, Over::Bar(_)) && self.panel.is_some() => self.close(),
                    _ => {}
                }
            }
            (LEFT, false) => {
                let same = self.pressed.take().is_some_and(|p| p == act);
                if same && !matches!(act, Act::None | Act::Slide(_)) {
                    self.act(act);
                }
            }
            (RIGHT, true) => {
                if let Some(alt) = spot.map(|s| s.alt).filter(|a| *a != Act::None) {
                    self.act(alt);
                }
            }
            (MIDDLE, true) => {
                if let Act::Task(id) = act {
                    self.act(if self.st.cfg.bar.middle_click_closes { Act::CloseWindows(id) } else { Act::Launch(id) });
                }
            }
            _ => {}
        }
    }
    fn wheel(&mut self, pixels: f32) {
        match self.over {
            Over::Panel => {
                if let Some(p) = &mut self.panel {
                    let to = (p.scroll + pixels).clamp(0.0, p.out.scroll_max);
                    p.dirty |= to != p.scroll;
                    p.scroll = to;
                }
            }
            Over::Bar(i) => {
                let on = self.bars.get(i).and_then(|b| b.row.iter().find(|r| r.1.contains(self.at.0, self.at.1)));
                if on.is_some_and(|r| matches!(r.0, Island::Status | Island::Pill)) {
                    self.ask(Ask::Step(-pixels.signum() * 0.03));
                }
            }
            _ => {}
        }
    }
    fn key(&mut self, e: &KeyEvent) {
        let Some(what) = self.panel.as_ref().filter(|p| !p.closing).map(|p| p.what.clone()) else { return };
        let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
        let writing = self.st.field;
        match e.keysym {
            Keysym::Escape => {
                let back = self.panel.as_ref().and_then(|p| p.back.clone());
                match (back, writing) {
                    (Some(b), _) => self.open(b),
                    (_, Some(f)) if what != What::Start => {
                        self.st.drafts.remove(&f);
                        self.st.field = None;
                        self.touch();
                    }
                    _ => self.close(),
                }
            }
            Keysym::Return | Keysym::KP_Enter => {
                let at = self.panel.as_ref().and_then(|p| p.out.spots.get(p.focus?)).map(|s| s.act.clone());
                match (at, writing) {
                    (Some(a), _) => self.act(a),
                    (None, Some(f)) => self.submit(f),
                    _ => {}
                }
            }
            Keysym::Up | Keysym::Down if writing == Some(Field::Search) && !self.st.hits.is_empty() => {
                let n = self.st.hits.len();
                self.st.selected = (self.st.selected + if e.keysym == Keysym::Up { n - 1 } else { 1 }) % n;
                self.touch();
            }
            Keysym::Up => self.go(Dir::Up),
            Keysym::Down => self.go(Dir::Down),
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                if let Some(p) = &mut self.panel {
                    let mut seen: Vec<usize> = p.out.spots.iter().enumerate().filter(|s| s.1.r.w > 1.0 && s.1.r.h > 1.0).map(|s| s.0).collect();
                    // Lines from the top, each from the left, however they were drawn.
                    seen.sort_by_key(|i| (p.out.spots[*i].r.cy() as i32 / 12, p.out.spots[*i].r.x as i32));
                    let at = p.focus.and_then(|f| seen.iter().position(|s| *s == f));
                    let n = seen.len().max(1);
                    let next = match (at, shift || e.keysym == Keysym::ISO_Left_Tab) {
                        (None, false) => 0,
                        (None, true) => n - 1,
                        (Some(a), false) => (a + 1) % n,
                        (Some(a), true) => (a + n - 1) % n,
                    };
                    p.focus = seen.get(next).copied();
                    p.dirty = true;
                }
            }
            Keysym::Left if writing.is_none_or(|f| self.st.draft(f).is_empty()) => self.go(Dir::Left),
            Keysym::Right if writing.is_none_or(|f| self.st.draft(f).is_empty()) => self.go(Dir::Right),
            _ => {
                let Some(f) = writing else { return };
                let t = self.st.drafts.entry(f).or_default();
                let before = t.text.clone();
                let side = |one, word| if ctrl { word } else { one };
                match e.keysym {
                    Keysym::Left => t.go(side(Move::Left, Move::WordLeft), shift),
                    Keysym::Right => t.go(side(Move::Right, Move::WordRight), shift),
                    Keysym::Home => t.go(Move::Start, shift),
                    Keysym::End => t.go(Move::End, shift),
                    Keysym::BackSpace => t.delete(side(Move::Left, Move::WordLeft)),
                    Keysym::Delete => t.delete(side(Move::Right, Move::WordRight)),
                    Keysym::a if ctrl => t.select_all(),
                    _ if ctrl || self.mods.alt || self.mods.logo => return,
                    _ => match e.utf8.as_deref().filter(|s| !s.is_empty() && !s.chars().any(char::is_control)) {
                        Some(s) => t.insert(s),
                        None => return,
                    },
                }
                let changed = t.text != before;
                if let Some(p) = &mut self.panel {
                    p.focus = None;
                    if changed && f == Field::Search {
                        p.scroll = 0.0;
                    }
                }
                if changed && f == Field::Search {
                    self.st.find();
                }
                self.touch();
            }
        }
    }
    fn go(&mut self, dir: Dir) {
        let Some(p) = &mut self.panel else { return };
        let next = nearest(&p.out.spots, p.focus, dir);
        // What comes next in a list may still be below its edge.
        let step = match dir {
            Dir::Down if p.scroll < p.out.scroll_max => 92.0,
            Dir::Up if p.scroll > 0.0 => -92.0,
            _ => 0.0,
        };
        let in_list = |i: Option<usize>| i.and_then(|i| p.out.spots.get(i)).is_some_and(|s| s.r.h > 40.0);
        if step != 0.0 && in_list(p.focus) && !in_list(next) {
            p.scroll = (p.scroll + step).clamp(0.0, p.out.scroll_max);
        } else if next.is_some() {
            p.focus = next;
        }
        p.dirty = true;
    }
}

// ---- What the compositor says ----

impl CompositorHandler for Shell {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, scale: i32) {
        match (self.surface_is(surface), &mut self.panel) {
            (Over::Bar(i), _) => {
                self.bars[i].scale = scale.max(1);
                self.bars[i].dirty = true;
            }
            (Over::Panel, Some(p)) => {
                p.scale = scale.max(1);
                p.dirty = true;
            }
            _ => {}
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        match (self.surface_is(surface), &mut self.panel) {
            (Over::Bar(i), _) => self.bars[i].waiting = false,
            (Over::Panel, Some(p)) => p.waiting = false,
            _ => {}
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl OutputHandler for Shell {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.make_bars();
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        let name = self.outputs.info(&output).and_then(|i| i.name);
        if let Some(b) = self.bars.iter_mut().find(|b| b.output == output) {
            b.name = name;
            b.dirty = true;
        }
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        if self.panel.as_ref().is_some_and(|p| p.output == output) {
            self.drop_panel();
        }
        self.over = Over::Nothing;
        self.bars.retain(|b| b.output != output);
        self.make_bars();
    }
}

impl LayerShellHandler for Shell {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        match self.surface_is(layer.wl_surface()) {
            Over::Bar(i) => {
                self.bars.remove(i);
                self.over = Over::Nothing;
            }
            Over::Panel | Over::Beside => self.drop_panel(),
            Over::Nothing => {}
        }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        match (self.surface_is(layer.wl_surface()), &mut self.panel) {
            (Over::Bar(i), _) => {
                let b = &mut self.bars[i];
                if b.w != c.new_size.0 as i32 {
                    b.w = c.new_size.0 as i32;
                    b.dirty = true;
                    b.row.clear();
                }
            }
            (Over::Panel, Some(p)) => {
                p.dirty |= !p.ready;
                p.ready = true;
            }
            (Over::Beside, Some(p)) => {
                let Some((layer, viewport)) = &p.catcher else { return };
                let (w, h) = (c.new_size.0.max(1) as i32, c.new_size.1.max(1) as i32);
                // One clear pixel, as large as the screen. Without a viewport it has to be a whole picture.
                let (bw, bh) = if let Some(v) = viewport {
                    v.set_destination(w, h);
                    (1, 1)
                } else {
                    (w, h)
                };
                if let Ok((buffer, to)) = self.pool.create_buffer(bw, bh, bw * 4, wl_shm::Format::Argb8888) {
                    to.fill(0);
                    let _ = buffer.attach_to(layer.wl_surface());
                    layer.wl_surface().damage_buffer(0, 0, bw, bh);
                    layer.commit();
                }
            }
            _ => {}
        }
    }
}

impl SeatHandler for Shell {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat, c: Capability) {
        if c == Capability::Keyboard && self.keyboard.is_none() {
            let again = Box::new(|app: &mut Shell, _: &WlKeyboard, e: KeyEvent| app.key(&e));
            match self.seats.get_keyboard_with_repeat(qh, &seat, None, self.looper.clone(), again) {
                Ok(k) => self.keyboard = Some(k),
                Err(e) => eprintln!("smooth: no keyboard: {e}"),
            }
        }
        if c == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(qh);
            match self.seats.get_pointer_with_theme::<Shell, ()>(qh, &seat, self.shm.wl_shm(), surface, ThemeSpec::default()) {
                Ok(p) => self.pointer = Some(p),
                Err(e) => eprintln!("smooth: no pointer: {e}"),
            }
        }
        self.seat = Some(seat);
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat, c: Capability) {
        if c == Capability::Keyboard {
            if let Some(k) = self.keyboard.take().filter(|k| k.version() >= 3) {
                k.release();
            }
        }
        if c == Capability::Pointer {
            self.pointer = None;
            self.over = Over::Nothing;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        if self.seat.as_ref() == Some(&seat) {
            self.seat = None;
        }
    }
}

impl KeyboardHandler for Shell {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32, _: &[u32], _: &[Keysym]) {}
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {}
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, e: KeyEvent) {
        self.key(&e);
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, e: KeyEvent) {
        self.key(&e);
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, _: KeyEvent) {}
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, m: Modifiers, _: RawModifiers, _: u32) {
        self.mods = m;
    }
}

impl PointerHandler for Shell {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlPointer, events: &[PointerEvent]) {
        for e in events {
            let over = self.surface_is(&e.surface);
            match &e.kind {
                PointerEventKind::Enter { .. } => {
                    if let Some(p) = &self.pointer {
                        let _ = p.set_cursor(&self.conn, CursorIcon::Default);
                    }
                    self.move_to(over, e.position);
                }
                PointerEventKind::Motion { .. } => self.move_to(over, e.position),
                PointerEventKind::Leave { .. } => {
                    self.pressed = None;
                    self.move_to(Over::Nothing, e.position);
                }
                PointerEventKind::Press { button, .. } => self.button(*button, true),
                PointerEventKind::Release { button, .. } => self.button(*button, false),
                PointerEventKind::Axis { vertical, .. } => {
                    // A wheel tells steps as well, and one of them should go further than a finger does.
                    let steps = if vertical.value120 != 0 { vertical.value120 as f32 / 120.0 } else { vertical.discrete as f32 };
                    let pixels = if steps != 0.0 { steps * 60.0 } else { vertical.absolute as f32 };
                    if pixels != 0.0 {
                        self.wheel(pixels);
                    }
                }
            }
        }
    }
}

impl ShmHandler for Shell {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}
impl BackgroundEffectHandler for Shell {
    fn background_effect_state(&mut self) -> &mut BackgroundEffectState {
        &mut self.effects
    }
    fn update_capabilities(&mut self) {
        self.st.blur = self.effects.capabilities().is_some_and(|c| c.contains(Effect::Blur));
        self.st.restyle();
        self.touch();
    }
}
/// For objects that never say anything.
struct Quiet;
impl<I: Proxy> Dispatch2<I, Shell> for Quiet {
    fn event(&self, _: &mut Shell, _: &I, _: I::Event, _: &Connection, _: &QueueHandle<Shell>) {}
}
impl ProvidesRegistryState for Shell {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}
delegate_registry!(Shell);
delegate_dispatch2!(Shell);

impl Shell {
    /// Reads the settings again and starts over with all surfaces.
    pub fn reload(&mut self) {
        let (cfg, file) = settings();
        (self.st.cfg, self.st.config_file) = (cfg, file);
        self.painter.set_family(&self.st.cfg.look.font);
        self.st.restyle();
        self.st.order.clear();
        self.st.arrange();
        self.drop_panel();
        self.over = Over::Nothing;
        self.bars.clear();
        self.make_bars();
    }
    /// The fields of the state that a draft goes to.
    pub fn clear_field(&mut self, f: Field) {
        self.st.drafts.insert(f, TextBox::default());
        self.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_moved_and_faded() {
        let mut p = Pixmap::new(1, 2).unwrap();
        p.data_mut().copy_from_slice(&[10, 20, 30, 40, 50, 60, 70, 80]);
        let mut to = vec![9u8; 2 * 3 * 4];
        copy(&p, &mut to, 2, (1, 1.0));
        assert_eq!(to, [[0; 8], [30, 20, 10, 40, 0, 0, 0, 0], [70, 60, 50, 80, 0, 0, 0, 0]].concat());
        copy(&p, &mut to, 2, (-1, 0.5));
        assert_eq!(to[..4], [35, 30, 25, 40]);
        assert!(to[8..].iter().all(|v| *v == 0));
    }
    #[test]
    fn strips_fill_the_box() {
        let s = strips(40, 20.0);
        assert_eq!(s.iter().map(|s| s.1).sum::<i32>(), 40);
        assert!(s.iter().all(|s| s.1 >= 0 && s.2 >= 0 && s.2 <= 20));
        assert!(s[0].2 > 10 && s[s.len() - 2].2 == 0);
    }
    #[test]
    fn addresses_of_files() {
        assert_eq!((unescape("/a%20b/%C5%BC.png"), unescape("100%"), unescape("%zz")), ("/a b/ż.png".into(), "100%".into(), "%zz".into()));
    }
}
