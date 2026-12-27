//! Draws a view into a file, with made-up contents. For the pictures in the documentation, and for looking at a change
//! without a compositor. The tests draw everything this way, in every language.
use crate::apps::App;
use crate::bus::{Entry, Note, Track};
use crate::draw::{Canvas, Painter};
use crate::sound::{Clock, Device, Sound};
use crate::state::*;
use crate::sys::{Battery, Net, Stats};
use crate::ui::Ui;
use crate::views;
use resvg::tiny_skia::{Pixmap, PixmapPaint, Transform};
use smooth_core::config::{Config, Theme};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::i18n;
use smooth_core::store::{KeptTimer, OwnEvent, Todo};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const VIEWS: [&str; 7] = ["bar", "home", "start", "search", "quick", "power", "app"];

/// A Tuesday, early in the evening.
fn demo() -> State {
    // A file that nobody has, so that nothing of the user's is read or written.
    let nowhere = PathBuf::from("/nonexistent/smooth");
    let mut st = State::new(Config::default(), nowhere.join("config.toml"), nowhere);
    st.cfg.general.name = "Kim".into();
    st.now = Date::new(2026, 12, 29).at(18 * 60 + 24);
    st.day = st.today();
    st.blur = true;
    let app = |id: &str, name: &str| App { id: id.into(), name: name.into(), icon: id.into(), exec: id.into(), ..App::default() };
    st.apps = [
        ("ardour9", "Ardour"),
        ("audacity", "Audacity"),
        ("bitwig-studio", "Bitwig Studio"),
        ("carla", "Carla"),
        ("org.gnome.Calculator", "Calculator"),
        ("org.gnome.Nautilus", "Files"),
        ("firefox", "Firefox"),
        ("guitarix", "Guitarix"),
        ("hydrogen", "Hydrogen"),
        ("lmms", "LMMS"),
        ("musescore", "MuseScore"),
        ("qpwgraph", "qpwgraph"),
        ("cockos-reaper", "REAPER"),
        ("org.gnome.Ptyxis", "Terminal"),
        ("vital", "Vital"),
    ]
    .map(|(i, n)| app(i, n))
    .to_vec();
    st.cfg.bar.pins = Some(["firefox", "org.gnome.Nautilus", "org.gnome.Ptyxis", "cockos-reaper", "bitwig-studio"].map(String::from).to_vec());
    let win = |id, app: &str, title: &str, active| Win { id, app: app.into(), title: title.into(), active, ..Win::default() };
    st.wins = vec![win(1, "cockos-reaper", "Night drive.rpp", true), win(2, "firefox", "Nix manual", false), win(3, "qpwgraph", "qpwgraph", false), win(4, "cockos-reaper", "Mixer", false)];
    st.arrange();
    st.stats = Stats {
        cpu: 0.23,
        history: (0..40).map(|i| 0.2 + 0.16 * (i as f32 * 0.45).sin().abs() + 0.08 * (i % 3) as f32).collect(),
        memory: (9_800_000_000, 32_000_000_000),
        disk: (412_000_000_000, 1_000_000_000_000),
        down: 1_240_000,
        up: 86_000,
    };
    st.battery = Some(Battery { percent: 82, charging: false });
    st.net = Net { online: true, wireless: true, name: "wlan0".into() };
    st.net_name = "Studio".into();
    let device = |id, name: &str, used| Device { id, name: name.into(), used };
    st.sound = Some(Sound {
        volume: 0.62,
        muted: false,
        mic_muted: false,
        devices: vec![device(1, "Scarlett 2i2 USB", true), device(2, "HDMI", false)],
        clock: Some(Clock { rate: 48000, quantum: 128, fixed: true }),
    });
    st.track =
        Some(Track { player: "demo".into(), title: "Night drive (rough mix)".into(), artist: "Studio".into(), cover: String::new(), playing: true, length: 214.0, position: 73.0, at: Instant::now() });
    let note = |id, app: &str, title: &str, body: &str, ago| Note { id, app: app.into(), title: title.into(), body: body.into(), when: st.now - ago, ..Note::default() };
    st.notes =
        vec![Note { actions: vec![("open".into(), "Open".into())], ..note(1, "REAPER", "Render finished", "Night drive.wav, 3:34", 120) }, note(2, "Files", "Backup", "All projects are copied", 5400)];
    st.todos = [("Tune the bass", false), ("Bounce the stems", false), ("Order strings", true)].map(|(t, done)| Todo { text: t.into(), done, day: st.day }).to_vec();
    st.events = vec![OwnEvent { title: "Mixing with Ada".into(), start: st.day.at(20 * 60) }];
    st
}

/// The view as a picture, with `k` pixels to the unit.
fn picture(p: &mut Painter, name: &str, theme: Theme, language: &str, k: f32) -> Result<Pixmap, String> {
    let mut st = demo();
    (st.cfg.look.theme, st.cfg.general.language) = (theme, language.into());
    st.restyle();
    let what = match name {
        "bar" => None,
        "home" => Some(What::Home),
        "notifications" => {
            st.tab = Tab::Notes;
            Some(What::Home)
        }
        "timer" => {
            st.timer = KeptTimer { total: 1500, left: 1_100_000, at: crate::sys::utc_now(), paused: true, focus: true };
            st.track = None;
            Some(What::Home)
        }
        "start" => Some(What::Start),
        "search" => {
            st.field = Some(Field::Search);
            st.drafts.insert(Field::Search, TextBox::new("re"));
            st.find();
            Some(What::Start)
        }
        "quick" => Some(What::Quick),
        "power" => Some(What::Menu(Menu::Power)),
        "app" => Some(What::Menu(Menu::App("cockos-reaper".into()))),
        "tray" => {
            st.tray_menu = vec![
                Entry { id: 1, label: "Latency: 2.7 ms".into(), enabled: false, ..Entry::default() },
                Entry { line: true, ..Entry::default() },
                Entry { id: 2, label: "Start with the system".into(), enabled: true, on: Some(true), ..Entry::default() },
            ];
            Some(What::Menu(Menu::Tray("x".into())))
        }
        other => return Err(format!("{other}: there is {}", VIEWS.join(", "))),
    };
    let no = || "no memory for the picture".to_string();
    // The icons of this computer, if it has any of these programs.
    let themes = crate::icons::Themes::new(&crate::icons::theme());
    let mut draw = |st: &State| -> Result<Pixmap, String> {
        let Some(what) = &what else {
            let mut ui = Ui::new(st, p, Canvas::new(1500.0, views::BAR, k).ok_or_else(no)?);
            views::bar(&mut ui, 1500.0, None);
            return Ok(ui.canvas.pic);
        };
        let size = views::size(&mut Ui::new(st, p, Canvas::new(1.0, 1.0, k).ok_or_else(no)?), what, (1500.0, 960.0));
        Ok(views::paint(st, p, what, size, k, (None, None, 0.0)).ok_or_else(no)?.0.as_ref().clone())
    };
    draw(&st)?;
    for key in st.wanted.take() {
        let found = themes.find(&key.0, key.1).and_then(|f| crate::icons::load(&f, key.1));
        st.pictures.insert(key, found.map(std::rc::Rc::new));
    }
    draw(&st)
}

/// On a plain ground, since nothing is behind the glass here.
pub fn save(name: &str, file: &Path, theme: Theme, language: &str) -> Result<(), String> {
    let mut painter = Painter::new("")?;
    let view = picture(&mut painter, name, theme, if language.is_empty() { i18n::AUTO } else { language }, 2.0)?;
    let margin = 24;
    let mut out = Pixmap::new(view.width() + 2 * margin, view.height() + 2 * margin).ok_or("no memory for the picture")?;
    let ground = if theme == Theme::Light { [206, 212, 232] } else { [38, 34, 58] };
    out.fill(resvg::tiny_skia::Color::from_rgba8(ground[0], ground[1], ground[2], 255));
    out.draw_pixmap(margin as i32, margin as i32, view.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let png = image::RgbaImage::from_raw(out.width(), out.height(), out.data().to_vec()).ok_or("the picture has an odd size")?;
    png.save(file).map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_can_be_drawn_in_every_language() {
        let mut painter = Painter::new("").unwrap();
        for l in i18n::locales() {
            for v in VIEWS.iter().chain(&["notifications", "timer", "tray"]) {
                let p = picture(&mut painter, v, Theme::Dark, l.code, 0.5).unwrap();
                assert!(p.data().iter().any(|b| *b > 0), "{v} in {} is empty", l.code);
            }
        }
        i18n::set_language("en");
    }
}
