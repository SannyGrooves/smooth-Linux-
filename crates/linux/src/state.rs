//! Everything the views show, and what can be asked of the program. No Wayland and no D-Bus calls in here.
use crate::apps::App;
use crate::bus::{Entry, Item, Note, Track};
use crate::sound::Sound;
use crate::sys::{Backlight, Battery, Net, Stats};
use crate::{apps, sys};
use resvg::tiny_skia::Pixmap;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Config, Theme};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::store::{KeptTimer, OwnEvent, Todo};
use smooth_core::tasks::{self, Task};
use smooth_core::{calc, i18n, quickadd, search};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Home,
    Start,
    Quick,
    Menu(Menu),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    Power,
    /// An app on the bar, with its windows.
    App(String),
    /// An app in Start.
    StartApp(String),
    Tray(String),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Todo,
    Notes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Search,
    Timer,
    Todo,
    Event,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness,
    Track,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Act {
    #[default]
    None,
    Open(What),
    Launch(String),
    /// A click on an app on the bar: start it, bring it forward or put it away.
    Task(String),
    Window(u32),
    CloseWindows(String),
    Pin(String),
    PinStart(String),
    Result(usize),
    Player(&'static str),
    Slide(Slide),
    Mute,
    MuteMic,
    Device(u32),
    Buffer(u32),
    Quiet,
    Dark,
    Timer(i64),
    Focus,
    Pause,
    StopTimer,
    Tab(Tab),
    Check(usize),
    DeleteTodo(usize),
    Note(u32),
    Answer(u32, String),
    Dismiss(u32),
    DismissAll,
    Day(Date),
    Page(i32),
    DeleteEvent(usize),
    Session(Session),
    Tray(String),
    TrayMenu(String),
    TrayChoose(String, i32),
    ShowDesktop,
    Url(String),
    Network,
    Field(Field),
}

/// A window of some program, as the compositor lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Win {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub active: bool,
    pub minimised: bool,
    /// The names of the screens it is on.
    pub outputs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: Icon,
    pub act: Act,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Icon {
    /// The id of an app.
    App(String),
    Glyph(&'static str),
}

/// What the pill says for a moment.
#[derive(Clone, Debug, PartialEq)]
pub enum Flash {
    Volume,
    Mic,
    Brightness,
    Note(u32),
    Words(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pill {
    Flash,
    Timer,
    Media,
    Event,
    Idle,
}

/// Pictures by name and size. `None` while one is on its way, or when there is none.
type Pictures = HashMap<(String, u32), Option<Rc<Pixmap>>>;

pub struct State {
    pub cfg: Config,
    pub config_file: PathBuf,
    pub data: PathBuf,
    /// Local seconds.
    pub now: i64,
    pub palette: Palette,
    /// The colour taken from the wallpaper.
    pub wall: Option<Color>,
    pub blur: bool,
    pub apps: Vec<App>,
    pub wins: Vec<Win>,
    pub order: Vec<String>,
    pub tasks: Vec<Task>,
    /// Windows that were put away by “show desktop”.
    pub away: Vec<u32>,
    pub stats: Stats,
    pub battery: Option<Battery>,
    pub light: Option<Backlight>,
    pub sound: Option<Sound>,
    pub net: Net,
    pub net_name: String,
    pub track: Option<Track>,
    pub cover: Option<Rc<Pixmap>>,
    pub notes: Vec<Note>,
    pub flash: Option<(Flash, Instant)>,
    pub tray: Vec<Item>,
    pub tray_menu: Vec<Entry>,
    pub timer: KeptTimer,
    pub todos: Vec<Todo>,
    pub events: Vec<OwnEvent>,
    pub drafts: HashMap<Field, TextBox>,
    pub field: Option<Field>,
    pub hits: Vec<Hit>,
    pub selected: usize,
    pub tab: Tab,
    pub day: Date,
    pub pictures: Pictures,
    /// Pictures that a view wanted and that nobody has asked for yet.
    pub wanted: RefCell<HashSet<(String, u32)>>,
}

const NOTES_KEPT: usize = 100;

impl State {
    pub fn new(cfg: Config, config_file: PathBuf, data: PathBuf) -> State {
        use smooth_core::store::load;
        let now = sys::local_now();
        let timer: KeptTimer = load(&data.join("timer.json"));
        let mut st = State {
            palette: Palette::new(true, rgb(0x8b7bff), 0.8),
            todos: load(&data.join("todos.json")),
            events: load(&data.join("events.json")),
            timer,
            cfg,
            config_file,
            data,
            now,
            day: Date::of(now),
            wall: None,
            blur: false,
            apps: vec![],
            wins: vec![],
            order: vec![],
            tasks: vec![],
            away: vec![],
            stats: Stats::default(),
            battery: None,
            light: None,
            sound: None,
            net: Net::default(),
            net_name: String::new(),
            track: None,
            cover: None,
            notes: vec![],
            flash: None,
            tray: vec![],
            tray_menu: vec![],
            drafts: HashMap::new(),
            field: None,
            hits: vec![],
            selected: 0,
            tab: Tab::Todo,
            pictures: HashMap::new(),
            wanted: RefCell::default(),
        };
        st.restyle();
        st
    }

    pub fn dark(&self) -> bool {
        // There is no common way to ask a Wayland desktop, and most studios are dark.
        self.cfg.look.theme != Theme::Light
    }
    /// Works the colours and the language out again, after a change in the settings.
    pub fn restyle(&mut self) {
        let own = Color::parse(&self.cfg.look.accent).map(smooth_core::color::readable);
        let accent = own.or(self.wall).unwrap_or(rgb(0x8b7bff));
        // Without blur behind it, thin glass is hard to read.
        let least = if self.cfg.look.glass == smooth_core::config::Glass::Solid {
            0.95
        } else if self.blur {
            0.3
        } else {
            0.86
        };
        self.palette = Palette::new(self.dark(), accent, self.cfg.look.tint.max(least));
        i18n::set_language(i18n::resolve(&self.cfg.general.language, i18n::detect(&system_language())));
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::H24 => true,
            Clock::H12 => false,
            Clock::Auto => !["en_US", "en_CA", "en_AU", "en_PH"].iter().any(|l| locale("LC_TIME").starts_with(l)),
        }
    }
    pub fn clock(&self) -> String {
        smooth_core::date::clock(smooth_core::date::minutes(self.now), self.h24())
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }

    // ---- Apps and windows ----

    pub fn app(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn app_name(&self, id: &str) -> String {
        self.app(id).map_or_else(|| id.rsplit('.').next().filter(|l| !l.eq_ignore_ascii_case("exe")).unwrap_or(id).to_string(), |a| a.name.clone())
    }
    /// The name under which to look for its picture.
    pub fn app_icon<'a>(&'a self, id: &'a str) -> &'a str {
        if let Some(own) = self.cfg.bar.icons.get(id) {
            return own;
        }
        self.app(id).map(|a| a.icon.as_str()).filter(|i| !i.is_empty()).unwrap_or(id)
    }
    /// The task a window belongs to.
    pub fn task_id(&self, w: &Win) -> String {
        apps::owner(&w.app, &self.apps).map_or_else(|| w.app.clone(), |a| a.id.clone())
    }
    /// The user's pins, or for a start whatever is there of the usual programs.
    pub fn pins(&self) -> Vec<String> {
        const USUAL: [&[&str]; 3] =
            [&["firefox", "chromium-browser", "google-chrome"], &["com.rustyfiles.linux", "org.gnome.Nautilus", "org.kde.dolphin"], &["org.gnome.Ptyxis", "org.kde.konsole", "foot"]];
        match &self.cfg.bar.pins {
            Some(p) => p.clone(),
            None => USUAL.iter().filter_map(|c| c.iter().find(|id| self.app(id).is_some())).map(|s| s.to_string()).collect(),
        }
    }
    pub fn arrange(&mut self) {
        let windows: Vec<(isize, String)> = self.wins.iter().filter(|w| !w.app.is_empty()).map(|w| (w.id as isize, self.task_id(w))).collect();
        let pins = self.pins();
        self.tasks = tasks::arrange(&mut self.order, &pins, &windows, &self.cfg.bar.hidden_apps);
    }
    pub fn window(&self, id: isize) -> Option<&Win> {
        self.wins.iter().find(|w| w.id as isize == id)
    }
    pub fn picture(&self, name: &str, px: u32) -> Option<Rc<Pixmap>> {
        let key = (name.to_string(), px);
        match self.pictures.get(&key) {
            Some(p) => p.clone(),
            None => {
                self.wanted.borrow_mut().insert(key);
                None
            }
        }
    }

    // ---- What the pill says ----

    pub fn flash(&mut self, f: Flash, secs: f32) {
        self.flash = Some((f, Instant::now() + Duration::from_secs_f32(secs)));
    }
    pub fn pill(&self) -> Pill {
        if self.flash.is_some() {
            Pill::Flash
        } else if self.timer_left().is_some() {
            Pill::Timer
        } else if self.cfg.home.media && self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if self.soon().is_some() {
            Pill::Event
        } else {
            Pill::Idle
        }
    }
    /// The appointment within the next hour.
    pub fn soon(&self) -> Option<&OwnEvent> {
        self.events.iter().filter(|e| (self.now..self.now + 3600).contains(&e.start)).min_by_key(|e| e.start)
    }
    /// Seconds, rounded up, so that it does not say zero for a second.
    pub fn timer_left(&self) -> Option<i64> {
        self.timer.now(sys::utc_now()).map(|ms| (ms + 999) / 1000)
    }
    pub fn note(&mut self, n: Note) {
        self.notes.retain(|o| o.id != n.id);
        let id = n.id;
        let quiet = self.cfg.alerts.do_not_disturb || (self.timer.focus && self.timer_left().is_some());
        let muted = self.cfg.alerts.muted.iter().any(|m| m.eq_ignore_ascii_case(&n.app));
        if (n.urgent || !quiet && !muted) && self.cfg.alerts.in_pill {
            self.flash(Flash::Note(id), self.cfg.alerts.seconds as f32);
        }
        self.notes.insert(0, n);
        self.notes.truncate(NOTES_KEPT);
    }
    pub fn forget_note(&mut self, id: u32) {
        self.notes.retain(|n| n.id != id);
        if matches!(self.flash, Some((Flash::Note(f), _)) if f == id) {
            self.flash = None;
        }
    }

    // ---- Search ----

    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| &t.text)
    }
    pub fn find(&mut self) {
        let q = self.draft(Field::Search).trim().to_string();
        self.selected = 0;
        self.hits = if q.is_empty() { vec![] } else { self.search(&q) };
    }
    fn search(&self, q: &str) -> Vec<Hit> {
        use crate::glyphs as g;
        let hit = |title: String, sub: &str, icon, act| Hit { title, sub: sub.into(), icon: Icon::Glyph(icon), act };
        let mut out = vec![];
        if let Some(v) = calc::eval(q, i18n::decimal_comma()) {
            out.push(hit(calc::show(v), tr("Result"), g::EQUALS, Act::None));
        }
        if let Some(s) = quickadd::timer(q) {
            out.push(hit(format!("{} {}", tr("Timer"), i18n::exact(s)), tr("Command"), g::TIMER, Act::Timer(s)));
        }
        if let Some((name, url)) = search::shortcut(q) {
            out.push(hit(name.into(), tr("Web"), g::GLOBE, Act::Url(url)));
        }
        let mut found: Vec<(i32, &App)> = self.apps.iter().filter_map(|a| search::score(q, &a.name).or_else(|| search::score(q, &a.words).map(|s| s / 4)).map(|s| (s, a))).collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.len().cmp(&b.1.name.len())));
        out.extend(found.into_iter().take(6).map(|(_, a)| Hit { title: a.name.clone(), sub: tr("App").into(), icon: Icon::App(a.id.clone()), act: Act::Launch(a.id.clone()) }));
        for (label, icon, s) in SESSION {
            if q.chars().count() > 1 && search::score(q, tr(label)).is_some_and(|s| s > 500) {
                out.push(hit(tr(label).into(), tr("Command"), icon, Act::Session(s)));
            }
        }
        if let Some(url) = search::as_url(q) {
            out.push(hit(q.into(), tr("Open in the browser"), g::GLOBE, Act::Url(url)));
        }
        let engine = self.cfg.search.engine;
        out.push(hit(q.into(), &tr("Search with {}").replace("{}", engine.name()), g::SEARCH, Act::Url(engine.url(q))));
        out.truncate(8);
        out
    }

    // ---- What is kept ----

    pub fn save<T: serde::Serialize + ?Sized>(&self, file: &str, value: &T) {
        let path = self.data.join(file);
        let done = serde_json::to_string_pretty(value).map_err(std::io::Error::other).and_then(|t| smooth_core::store::write_atomic(&path, t.as_bytes()));
        if let Err(e) = done {
            eprintln!("smooth: {}: {e}", path.display());
        }
    }
    pub fn save_config(&self) {
        if let Err(e) = self.cfg.save(&self.config_file) {
            eprintln!("smooth: {}: {e}", self.config_file.display());
        }
    }
    pub fn start_timer(&mut self, secs: i64, focus: bool) {
        self.timer = KeptTimer { total: secs, left: secs * 1000, at: sys::utc_now(), paused: false, focus };
        self.save("timer.json", &self.timer);
    }
    pub fn pause_timer(&mut self) {
        let now = sys::utc_now();
        if let Some(left) = self.timer.now(now) {
            self.timer = KeptTimer { left, at: now, paused: !self.timer.paused, ..self.timer };
            self.save("timer.json", &self.timer);
        }
    }
    pub fn stop_timer(&mut self) {
        self.timer = KeptTimer::default();
        self.save("timer.json", &self.timer);
    }
}

pub const SESSION: [(&str, &str, Session); 5] = {
    use crate::glyphs as g;
    [
        ("Lock", g::LOCK, Session::Lock),
        ("Sleep", g::MOON, Session::Sleep),
        ("Sign out", g::SIGN_OUT, Session::SignOut),
        ("Restart", g::RESTART, Session::Restart),
        ("Shut down", g::POWER, Session::ShutDown),
    ]
};

/// One category of the locale, the way the C library picks it.
fn locale(category: &str) -> String {
    ["LC_ALL", category, "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default()
}
/// Such as `pl_PL`.
pub fn system_language() -> String {
    locale("LC_MESSAGES").split(['.', '@']).next().unwrap_or_default().to_string()
}
/// The names under which a `.desktop` file may have a translation, the most precise first.
pub fn desktop_languages() -> Vec<String> {
    let full = system_language();
    let short = full.split('_').next().unwrap_or_default().to_string();
    let mut all = vec![full, short];
    all.dedup();
    all.retain(|l| !l.is_empty() && l != "C" && l != "POSIX");
    all
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn empty() -> State {
        let nowhere = std::env::temp_dir().join(format!("smooth-none-{}", std::process::id()));
        State::new(Config::default(), nowhere.join("config.toml"), nowhere)
    }
    fn app(id: &str, name: &str) -> App {
        App { id: id.into(), name: name.into(), exec: id.into(), ..App::default() }
    }

    #[test]
    fn search_puts_the_app_before_the_web() {
        let mut st = empty();
        st.apps = vec![app("ardour9", "Ardour"), app("org.gnome.Calculator", "Calculator")];
        let titles = |st: &mut State, q: &str| {
            st.drafts.insert(Field::Search, TextBox::new(q));
            st.find();
            st.hits.iter().map(|h| h.title.clone()).collect::<Vec<_>>()
        };
        assert_eq!(titles(&mut st, "ard"), ["Ardour", "ard"]);
        assert_eq!(titles(&mut st, "2*21")[0], "42");
        assert!(matches!(st.hits[0].act, Act::None));
        assert!(titles(&mut st, " ").is_empty());
        titles(&mut st, "timer 10");
        assert_eq!(st.hits[0].act, Act::Timer(600));
        titles(&mut st, "restart");
        assert_eq!(st.hits[0].act, Act::Session(Session::Restart));
    }
    #[test]
    fn quiet_keeps_notifications_out_of_the_pill() {
        let mut st = empty();
        let note = |id, urgent| Note { id, urgent, title: "x".into(), ..Note::default() };
        st.cfg.alerts.do_not_disturb = true;
        st.note(note(1, false));
        assert_eq!((st.notes.len(), st.pill()), (1, Pill::Idle));
        st.note(note(2, true));
        assert_eq!(st.flash.as_ref().map(|f| &f.0), Some(&Flash::Note(2)));
        st.forget_note(2);
        assert_eq!((st.notes.len(), st.pill()), (1, Pill::Idle));
        // The same number again is the same notification, changed.
        st.note(note(1, false));
        assert_eq!(st.notes.len(), 1);
    }
    #[test]
    fn windows_of_an_unknown_program_have_a_button_too() {
        let mut st = empty();
        st.apps = vec![app("ardour9", "Ardour")];
        st.cfg.bar.pins = Some(vec!["ardour9".into()]);
        let win = |id, app: &str| Win { id, app: app.into(), ..Win::default() };
        st.wins = vec![win(1, "live.exe"), win(2, "ardour9"), win(3, "")];
        st.arrange();
        assert_eq!(st.tasks.iter().map(|t| (t.id.as_str(), t.windows.len(), t.pinned)).collect::<Vec<_>>(), [("ardour9", 1, true), ("live.exe", 1, false)]);
        assert_eq!((st.app_name("live.exe"), st.app_name("ardour9")), ("live.exe".into(), "Ardour".into()));
    }
    #[test]
    fn a_paused_timer_stands_still() {
        let mut st = empty();
        st.timer = KeptTimer { total: 60, left: 30_000, at: sys::utc_now() - 100, paused: true, focus: false };
        assert_eq!((st.timer_left(), st.pill()), (Some(30), Pill::Timer));
        st.timer.paused = false;
        assert_eq!((st.timer_left(), st.pill()), (None, Pill::Idle));
    }
}
