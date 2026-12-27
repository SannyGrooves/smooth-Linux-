//! What comes over D-Bus: players, notifications, tray icons, the name of the network, and brightness.
use crate::draw;
use resvg::tiny_skia::Pixmap;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::{Header, Type};
use zbus::zvariant::{OwnedValue, Value};
use zbus::MatchRule;

pub enum Event {
    Track(Option<Track>),
    Note(Note),
    /// The program that sent it took it back.
    NoteGone(u32),
    Tray(Vec<Item>),
    /// The menu of a tray icon, or what became of it.
    Menu(String, Vec<Entry>),
    /// The name of the network, if somebody knows one.
    Network(String),
}
type Tell = Arc<dyn Fn(Event) + Send + Sync>;

fn spawn(name: &str, f: impl FnOnce() -> zbus::Result<()> + Send + 'static) {
    let label = name.to_string();
    let run = move || {
        if let Err(e) = f() {
            eprintln!("smooth: {label}: {e}");
        }
    };
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(run) {
        eprintln!("smooth: {name}: {e}");
    }
}

/// Calls `f` for every signal that fits, for as long as the bus is there.
fn listen(conn: &Connection, rule: zbus::Result<MatchRule<'static>>, f: impl Fn(&zbus::Message)) -> zbus::Result<()> {
    for m in MessageIterator::for_match_rule(rule?, conn, Some(256))? {
        f(&m?);
    }
    Ok(())
}
fn signals() -> zbus::match_rule::Builder<'static> {
    MatchRule::builder().msg_type(Type::Signal)
}
fn properties(conn: &Connection, dest: &str, path: &str, interface: &str) -> zbus::Result<HashMap<String, OwnedValue>> {
    Proxy::new(conn, dest.to_string(), path.to_string(), "org.freedesktop.DBus.Properties")?.call("GetAll", &(interface,))
}
fn text(map: &HashMap<String, OwnedValue>, key: &str) -> String {
    map.get(key).and_then(|v| v.downcast_ref::<&str>().ok()).unwrap_or_default().to_string()
}

// ---- Players ----

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// The name of the player on the bus.
    pub player: String,
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub playing: bool,
    /// Seconds.
    pub length: f64,
    pub position: f64,
    /// When the position was read.
    pub at: Instant,
}
impl Track {
    pub fn now(&self) -> f64 {
        let gone = if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        (self.position + gone).min(self.length.max(self.position))
    }
}

const MPRIS: &str = "org.mpris.MediaPlayer2";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";

/// What a player says about itself. `None` when it has nothing loaded.
fn track(player: &str, p: &HashMap<String, OwnedValue>) -> Option<Track> {
    let status = text(p, "PlaybackStatus");
    if status.is_empty() || status == "Stopped" {
        return None;
    }
    let meta: HashMap<String, OwnedValue> = p.get("Metadata").and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok()).unwrap_or_default();
    // The standard says a signed number of microseconds. Not everybody keeps to it.
    let micros = |v: Option<&OwnedValue>| {
        v.and_then(|v| match &**v {
            Value::I64(n) => Some(*n as f64),
            Value::U64(n) => Some(*n as f64),
            Value::I32(n) => Some(*n as f64),
            Value::F64(n) => Some(*n),
            _ => None,
        })
        .filter(|n| n.is_finite())
        .unwrap_or(0.0)
        .max(0.0)
            / 1e6
    };
    let artist = meta.get("xesam:artist").and_then(|v| v.try_clone().ok()).and_then(|v| Vec::<String>::try_from(v).ok()).unwrap_or_default().join(", ");
    Some(Track {
        player: player.into(),
        title: text(&meta, "xesam:title"),
        artist,
        cover: text(&meta, "mpris:artUrl"),
        playing: status == "Playing",
        length: micros(meta.get("mpris:length")),
        position: micros(p.get("Position")),
        at: Instant::now(),
    })
}
fn current(conn: &Connection) -> zbus::Result<Option<Track>> {
    let names = zbus::blocking::fdo::DBusProxy::new(conn)?.list_names()?;
    let players = names.iter().map(|n| n.as_str()).filter(|n| n.starts_with("org.mpris.MediaPlayer2."));
    let mut all: Vec<Track> = players.filter_map(|n| track(n, &properties(conn, n, MPRIS_PATH, "org.mpris.MediaPlayer2.Player").ok()?)).collect();
    all.sort_by_key(|t| !t.playing);
    Ok(all.into_iter().next())
}

// ---- Notifications ----

#[derive(Clone, Debug, Default)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub icon: String,
    pub title: String,
    pub body: String,
    /// `(key, words)`. The key `default` is a click on the notification itself.
    pub actions: Vec<(String, String)>,
    pub urgent: bool,
    /// Not worth keeping, such as a change of the volume.
    pub fleeting: bool,
    /// Local seconds.
    pub when: i64,
}

struct Server {
    tell: Tell,
    last: u32,
}

/// Notifications may carry a little HTML. Only the words are shown.
pub fn plain(s: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(at) = rest.find(['<', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let tag = |r: &str| r[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/').then(|| r.find('>')).flatten();
        let entities = [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"'), ("&apos;", '\''), ("&#39;", '\'')];
        if let Some((e, c)) = entities.iter().find(|(e, _)| rest.starts_with(e)) {
            out.push(*c);
            rest = &rest[e.len()..];
        } else if let Some(end) = rest.starts_with('<').then(|| tag(rest)).flatten() {
            rest = &rest[end + 1..];
        } else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)] // The standard has so many.
    fn notify(&mut self, app_name: &str, replaces_id: u32, app_icon: &str, summary: &str, body: &str, actions: Vec<String>, hints: HashMap<String, OwnedValue>, _expire_timeout: i32) -> u32 {
        let id = if replaces_id > 0 {
            replaces_id
        } else {
            self.last = self.last.checked_add(1).unwrap_or(1);
            self.last
        };
        let hint = |k: &str| text(&hints, k);
        let icon = [app_icon.to_string(), hint("image-path"), hint("image_path"), hint("desktop-entry")].into_iter().find(|i| !i.is_empty()).unwrap_or_default();
        let note = Note {
            id,
            app: app_name.into(),
            icon: icon.strip_prefix("file://").unwrap_or(&icon).to_string(),
            title: plain(summary),
            body: plain(body),
            actions: actions.as_chunks::<2>().0.iter().map(|[k, l]| (k.clone(), l.clone())).collect(),
            urgent: hints.get("urgency").and_then(|v| v.downcast_ref::<u8>().ok()) == Some(2),
            fleeting: hints.get("transient").and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false) || hints.contains_key("x-canonical-private-synchronous"),
            when: crate::sys::local_now(),
        };
        (self.tell)(Event::Note(note));
        id
    }
    fn close_notification(&self, id: u32) {
        (self.tell)(Event::NoteGone(id));
    }
    fn get_capabilities(&self) -> Vec<&'static str> {
        vec!["actions", "body", "persistence"]
    }
    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("Smooth", "Smooth", env!("CARGO_PKG_VERSION"), "1.2")
    }
}

// ---- Tray ----

const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

#[derive(Clone)]
pub struct Item {
    /// Name on the bus and path, which is also how other programs know it.
    pub key: String,
    owner: String,
    dest: String,
    path: String,
    menu: String,
    pub title: String,
    pub icon: String,
    pub picture: Option<Arc<Pixmap>>,
    /// It only has a menu, so an ordinary click opens that.
    pub only_menu: bool,
    /// It has something to say, or wants to be out of sight.
    pub passive: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub line: bool,
    /// Ticked, if it can be.
    pub on: Option<bool>,
    /// How deep it is inside of other menus, which are shown unfolded.
    pub depth: usize,
}

struct Watcher {
    items: Arc<Mutex<Vec<Item>>>,
    tell: Tell,
}
type Pixels = Vec<(i32, i32, Vec<u8>)>;

/// The largest of the pictures it sends: ARGB, the first byte first.
fn picture(all: Pixels) -> Option<Pixmap> {
    let (w, h, data) = all.into_iter().filter(|(w, h, d)| *w > 0 && *h > 0 && *w <= 1024 && *h <= 1024 && d.len() == (*w * *h * 4) as usize).max_by_key(|p| p.0)?;
    let rgba = data.as_chunks::<4>().0.iter().flat_map(|[a, r, g, b]| [*r, *g, *b, *a]).collect();
    draw::fit(image::RgbaImage::from_raw(w as u32, h as u32, rgba)?, 44)
}

fn item(conn: &Connection, owner: &str, dest: &str, path: &str) -> zbus::Result<Item> {
    let p = properties(conn, dest, path, ITEM)?;
    let tip = p.get("ToolTip").and_then(|v| v.try_clone().ok()).and_then(|v| <(String, Pixels, String, String)>::try_from(v).ok()).map(|t| t.2).unwrap_or_default();
    let title = [plain(&tip), text(&p, "Title"), text(&p, "Id")].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
    let pixels = |k: &str| p.get(k).and_then(|v| v.try_clone().ok()).and_then(|v| Pixels::try_from(v).ok()).and_then(picture).map(Arc::new);
    let status = text(&p, "Status");
    let (icon, picture) = match status.as_str() {
        "NeedsAttention" if !text(&p, "AttentionIconName").is_empty() || pixels("AttentionIconPixmap").is_some() => (text(&p, "AttentionIconName"), pixels("AttentionIconPixmap")),
        _ => (text(&p, "IconName"), pixels("IconPixmap")),
    };
    // Some keep their icons in a folder of their own.
    let folder = text(&p, "IconThemePath");
    let own = ["png", "svg"].iter().map(|e| format!("{folder}/{icon}.{e}")).find(|f| !folder.is_empty() && !icon.contains('/') && std::path::Path::new(f).is_file());
    Ok(Item {
        key: format!("{dest}{path}"),
        owner: owner.into(),
        dest: dest.into(),
        path: path.into(),
        menu: p.get("Menu").and_then(|v| v.downcast_ref::<zbus::zvariant::ObjectPath>().ok()).map(|m| m.to_string()).filter(|m| m != "/NO_DBUSMENU").unwrap_or_default(),
        title,
        icon: own.unwrap_or(icon),
        picture,
        only_menu: p.get("ItemIsMenu").and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false),
        passive: status == "Passive",
    })
}

impl Watcher {
    fn add(&self, conn: &Connection, owner: String, dest: String, path: String) {
        let (items, tell, conn) = (self.items.clone(), self.tell.clone(), conn.clone());
        // Asked from another thread: the program waits for our answer before it gives its own.
        spawn("tray item", move || {
            let new = item(&conn, &owner, &dest, &path)?;
            let mut all = lock(&items);
            all.retain(|i| i.key != new.key);
            all.push(new);
            tell(Event::Tray(all.clone()));
            Ok(())
        });
    }
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str, #[zbus(header)] h: Header<'_>, #[zbus(connection)] conn: &zbus::Connection) {
        let sender = h.sender().map(|s| s.to_string()).unwrap_or_default();
        // Either the name of the program, or the path of the item in the program that calls.
        let (dest, path) = if service.starts_with('/') { (sender.clone(), service.to_string()) } else { (service.to_string(), "/StatusNotifierItem".into()) };
        self.add(&conn.clone().into(), sender, dest, path);
    }
    fn register_status_notifier_host(&self, _service: &str) {}
    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        lock(&self.items).iter().map(|i| i.key.clone()).collect()
    }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
    #[zbus(signal)]
    async fn status_notifier_host_registered(e: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// A menu as a flat list; menus inside of it follow their name, further in.
fn entries(layout: Layout, depth: usize, out: &mut Vec<Entry>) {
    // Nobody has that many, and nobody should be able to make us draw them.
    if depth > 4 || out.len() > 200 {
        return;
    }
    for child in layout.2 {
        let Ok(child) = Layout::try_from(child) else { continue };
        let (id, p) = (child.0, &child.1);
        let flag = |k: &str| p.get(k).and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(true);
        if !flag("visible") {
            continue;
        }
        let label = text(p, "label").replace("__", "\0").replace('_', "").replace('\0', "_");
        let on = (!text(p, "toggle-type").is_empty()).then(|| p.get("toggle-state").and_then(|v| v.downcast_ref::<i32>().ok()) == Some(1));
        let folder = !child.2.is_empty();
        out.push(Entry { id, label, enabled: flag("enabled") && !folder, line: text(p, "type") == "separator", on, depth });
        entries(child, depth + 1, out);
    }
}
fn read_menu(conn: &Connection, i: &Item, about: bool) -> zbus::Result<Vec<Entry>> {
    let p = Proxy::new(conn, i.dest.clone(), i.menu.clone(), MENU)?;
    if about {
        // Many fill their menu only now. Those that do not know the question are fine too.
        let _ = p.call::<_, _, bool>("AboutToShow", &(0i32,));
    }
    let (_, root): (u32, Layout) = p.call("GetLayout", &(0i32, -1i32, Vec::<&str>::new()))?;
    let mut out = vec![];
    entries(root, 0, &mut out);
    Ok(out)
}

// ---- All of it ----

/// The connection, and what is done with it when somebody clicks.
#[derive(Clone)]
pub struct Bus {
    session: Option<Connection>,
    items: Arc<Mutex<Vec<Item>>>,
    tell: Tell,
    /// The tray icon whose menu is open.
    open: Arc<Mutex<Option<String>>>,
}

impl Bus {
    /// Without a bus the bar still runs, only without all of this. With `try_only` nothing is taken over from another shell.
    pub fn new(tell: impl Fn(Event) + Send + Sync + 'static, try_only: bool, notes: bool) -> Bus {
        let tell: Tell = Arc::new(tell);
        let mut bus = Bus { session: None, items: Arc::default(), tell, open: Arc::default() };
        match Connection::session() {
            Ok(c) => bus.session = Some(c),
            Err(e) => eprintln!("smooth: no session bus, so no music, notifications or tray: {e}"),
        }
        bus.players();
        if !try_only {
            if notes {
                bus.serve_notes();
            }
            bus.serve_tray();
        }
        bus.network();
        bus
    }

    fn players(&self) {
        let Some(conn) = self.session.clone() else { return };
        for which in ["changes", "seeks", "names"] {
            let (conn, tell) = (conn.clone(), self.tell.clone());
            spawn("players", move || {
                let rule = match which {
                    "changes" => signals().interface("org.freedesktop.DBus.Properties")?.path(MPRIS_PATH)?.build(),
                    "seeks" => signals().interface("org.mpris.MediaPlayer2.Player")?.member("Seeked")?.path(MPRIS_PATH)?.build(),
                    _ => signals().interface("org.freedesktop.DBus")?.member("NameOwnerChanged")?.arg0ns(MPRIS)?.build(),
                };
                if which == "changes" {
                    tell(Event::Track(current(&conn)?));
                }
                listen(&conn.clone(), Ok(rule), |_| {
                    if let Ok(t) = current(&conn) {
                        tell(Event::Track(t));
                    }
                })
            });
        }
    }
    fn serve_notes(&self) {
        let Some(conn) = &self.session else { return };
        let server = Server { tell: self.tell.clone(), last: 0 };
        let done = conn
            .object_server()
            .at("/org/freedesktop/Notifications", server)
            .and_then(|_| conn.request_name_with_flags("org.freedesktop.Notifications", zbus::fdo::RequestNameFlags::DoNotQueue.into()));
        if let Err(e) = done {
            eprintln!("smooth: another program shows the notifications: {e}");
        }
    }
    fn serve_tray(&self) {
        let Some(conn) = self.session.clone() else { return };
        let watcher = Watcher { items: self.items.clone(), tell: self.tell.clone() };
        if let Err(e) = conn.object_server().at("/StatusNotifierWatcher", watcher).and_then(|_| conn.request_name_with_flags(WATCHER, zbus::fdo::RequestNameFlags::DoNotQueue.into())) {
            eprintln!("smooth: another program has the tray: {e}");
            return;
        }
        // Programs that were there before us look for a tray again when they hear this.
        let _ = conn.emit_signal(None::<&str>, "/StatusNotifierWatcher", WATCHER, "StatusNotifierHostRegistered", &());
        let (c, bus) = (conn.clone(), self.clone());
        spawn("tray changes", move || {
            listen(&c, signals().interface(ITEM).map(|r| r.build()), |m| {
                let Some(sender) = m.header().sender().map(|s| s.to_string()) else { return };
                let mine: Vec<Item> = lock(&bus.items).iter().filter(|i| i.owner == sender).cloned().collect();
                for old in mine {
                    let Ok(new) = item(&c, &old.owner, &old.dest, &old.path) else { continue };
                    let mut all = lock(&bus.items);
                    if let Some(place) = all.iter_mut().find(|i| i.key == new.key) {
                        *place = new;
                    }
                    (bus.tell)(Event::Tray(all.clone()));
                }
            })
        });
        let (c, bus) = (conn.clone(), self.clone());
        spawn("tray menus", move || {
            listen(&c, signals().interface(MENU).map(|r| r.build()), |m| {
                let sender = m.header().sender().map(|s| s.to_string());
                let Some(key) = lock(&bus.open).clone() else { return };
                let Some(i) = bus.item(&key).filter(|i| Some(&i.owner) == sender.as_ref()) else { return };
                if let Ok(menu) = read_menu(&c, &i, false) {
                    (bus.tell)(Event::Menu(key, menu));
                }
            })
        });
        let (items, tell) = (self.items.clone(), self.tell.clone());
        spawn("tray names", move || {
            let rule = signals().interface("org.freedesktop.DBus").and_then(|r| r.member("NameOwnerChanged")).map(|r| r.build());
            listen(&conn, rule, |m| {
                let Ok((name, _, new)) = m.body().deserialize::<(String, String, String)>() else { return };
                let mut all = lock(&items);
                let before = all.len();
                all.retain(|i| !new.is_empty() || (i.owner != name && i.dest != name));
                if all.len() != before {
                    tell(Event::Tray(all.clone()));
                }
            })
        });
    }
    fn network(&self) {
        let tell = self.tell.clone();
        const NM: &str = "org.freedesktop.NetworkManager";
        spawn("network", move || {
            let conn = Connection::system()?;
            let read = || -> zbus::Result<String> {
                let p = properties(&conn, NM, "/org/freedesktop/NetworkManager", NM)?;
                let path = p.get("PrimaryConnection").and_then(|v| v.downcast_ref::<zbus::zvariant::ObjectPath>().ok()).map(|p| p.to_string()).filter(|p| p.len() > 1);
                path.map_or(Ok(String::new()), |path| Ok(text(&properties(&conn, NM, &path, "org.freedesktop.NetworkManager.Connection.Active")?, "Id")))
            };
            tell(Event::Network(read().unwrap_or_default()));
            let rule = signals().interface("org.freedesktop.DBus.Properties").and_then(|r| r.path("/org/freedesktop/NetworkManager")).map(|r| r.build());
            listen(&conn, rule, |m| {
                // The strength of the signal changes all the time; only another connection matters.
                let changed = m.body().deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>().is_ok_and(|b| b.1.contains_key("PrimaryConnection"));
                if changed {
                    tell(Event::Network(read().unwrap_or_default()));
                }
            })
        });
    }

    fn item(&self, key: &str) -> Option<Item> {
        lock(&self.items).iter().find(|i| i.key == key).cloned()
    }
    /// Asks somebody to do something, on a thread of its own: a program that hangs must not hold up the bar.
    fn call(&self, what: &str, f: impl FnOnce(&Connection) -> zbus::Result<()> + Send + 'static) {
        let Some(conn) = self.session.clone() else { return };
        spawn(what, move || f(&conn));
    }
    /// `PlayPause`, `Next` or `Previous`.
    pub fn player(&self, t: &Track, what: &'static str) {
        let player = t.player.clone();
        self.call("player", move |c| Proxy::new(c, player, MPRIS_PATH, "org.mpris.MediaPlayer2.Player")?.call::<_, _, ()>(what, &()));
    }
    pub fn seek(&self, t: &Track, to: f64) {
        let (player, by, tell) = (t.player.clone(), ((to - t.now()) * 1e6) as i64, self.tell.clone());
        self.call("player", move |c| {
            Proxy::new(c, player, MPRIS_PATH, "org.mpris.MediaPlayer2.Player")?.call::<_, _, ()>("Seek", &(by,))?;
            tell(Event::Track(current(c)?));
            Ok(())
        });
    }
    /// Tells the sender that its notification was clicked, or is gone.
    pub fn answer(&self, id: u32, action: Option<String>) {
        self.call("notification", move |c| {
            const AT: (&str, &str) = ("/org/freedesktop/Notifications", "org.freedesktop.Notifications");
            if let Some(a) = action {
                c.emit_signal(None::<&str>, AT.0, AT.1, "ActionInvoked", &(id, a))?;
            }
            // 2: by the user.
            c.emit_signal(None::<&str>, AT.0, AT.1, "NotificationClosed", &(id, 2u32))
        });
    }
    pub fn tray_click(&self, key: &str) {
        let Some(i) = self.item(key) else { return };
        self.call("tray", move |c| Proxy::new(c, i.dest, i.path, ITEM)?.call::<_, _, ()>("Activate", &(0i32, 0i32)));
    }
    /// Reads the menu of an icon; it arrives as an event. `false` if it has none that we could show.
    pub fn tray_menu(&self, key: &str) -> bool {
        let Some(i) = self.item(key).filter(|i| !i.menu.is_empty()) else { return false };
        *lock(&self.open) = Some(key.to_string());
        let (tell, key) = (self.tell.clone(), key.to_string());
        self.call("tray menu", move |c| {
            tell(Event::Menu(key, read_menu(c, &i, true)?));
            Ok(())
        });
        true
    }
    pub fn tray_closed(&self) {
        *lock(&self.open) = None;
    }
    pub fn tray_choose(&self, key: &str, id: i32) {
        let Some(i) = self.item(key) else { return };
        self.call("tray menu", move |c| Proxy::new(c, i.dest, i.menu, MENU)?.call::<_, _, ()>("Event", &(id, "clicked", Value::from(0i32), 0u32)));
    }
    /// The program that owns the session may set the brightness without being root.
    pub fn brightness(&self, name: String, value: u32) {
        spawn("brightness", move || {
            let c = Connection::system()?;
            Proxy::new(&c, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session")?.call::<_, _, ()>("SetBrightness", &("backlight", name, value))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(v: impl Into<Value<'a>>) -> OwnedValue {
        v.into().try_to_owned().unwrap()
    }

    #[test]
    fn only_the_words_of_a_notification() {
        assert_eq!(plain("<b>Export</b> done:\n mix &amp; <a href=\"x\">master</a>"), "Export done: mix & master");
        assert_eq!(plain("a < b & c <3 &lt;b&gt;"), "a < b & c <3 <b>");
        assert_eq!(plain("open <b"), "open <b");
    }
    #[test]
    fn a_player_with_odd_numbers() {
        let meta: HashMap<String, OwnedValue> =
            HashMap::from([("xesam:title".into(), value("Take 3")), ("xesam:artist".into(), value(vec!["A", "B"])), ("mpris:length".into(), value(200_000_000u64))]);
        let mut p: HashMap<String, OwnedValue> = HashMap::from([("PlaybackStatus".into(), value("Paused")), ("Metadata".into(), value(meta)), ("Position".into(), value(5_000_000i64))]);
        let t = track("x", &p).unwrap();
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.length, t.now(), t.playing), ("Take 3", "A, B", 200.0, 5.0, false));
        p.insert("PlaybackStatus".into(), value("Stopped"));
        assert!(track("x", &p).is_none());
        assert!(track("x", &HashMap::new()).is_none());
    }
    #[test]
    fn a_menu_is_unfolded() {
        let entry = |id: i32, props: Vec<(&str, OwnedValue)>, children: Vec<OwnedValue>| -> OwnedValue {
            let props: HashMap<String, OwnedValue> = props.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            value(zbus::zvariant::Structure::from((id, props, children.into_iter().map(Value::from).collect::<Vec<_>>())))
        };
        let inner = entry(3, vec![("label", value("Deep")), ("toggle-type", value("checkmark")), ("toggle-state", value(1i32))], vec![]);
        let root = (
            0,
            HashMap::new(),
            vec![
                entry(1, vec![("label", value("_Check __now"))], vec![]),
                entry(2, vec![("label", value("More"))], vec![inner]),
                entry(4, vec![("visible", value(false))], vec![]),
                entry(5, vec![("type", value("separator"))], vec![]),
            ],
        );
        let mut out = vec![];
        entries(root, 0, &mut out);
        let short: Vec<_> = out.iter().map(|e| (e.id, e.label.as_str(), e.enabled, e.line, e.on, e.depth)).collect();
        assert_eq!(short, [(1, "Check _now", true, false, None, 0), (2, "More", false, false, None, 0), (3, "Deep", true, false, Some(true), 1), (5, "", true, true, None, 0)]);
    }
    #[test]
    fn pictures_of_the_wrong_size_are_left_out() {
        assert!(picture(vec![(2, 2, vec![0; 15]), (-1, 4, vec![]), (0, 0, vec![])]).is_none());
        let pic = picture(vec![(1, 1, vec![255, 0, 0, 9]), (2, 2, [255, 200, 10, 20].repeat(4))]).unwrap();
        assert_eq!(pic.pixel(20, 20).map(|p| (p.red(), p.green(), p.blue())), Some((200, 10, 20)));
    }
}
