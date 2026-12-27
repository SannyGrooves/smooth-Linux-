//! What a click, a key or a command does.
use crate::app::{Over, Shell};
use crate::apps;
use crate::sound::Ask;
use crate::state::*;
use smooth_core::config::Theme;
use smooth_core::i18n::tr;
use smooth_core::quickadd;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks;

impl Shell {
    pub fn act(&mut self, a: Act) {
        match a {
            Act::None => {}
            Act::Open(w) => self.toggle(w),
            Act::Launch(id) => {
                self.launch(&id);
                self.close();
            }
            Act::Task(id) => {
                self.task(&id);
                self.close();
            }
            Act::Window(w) => {
                self.activate(w);
                self.close();
            }
            Act::CloseWindows(id) => {
                for w in self.windows_of(&id) {
                    if let Some(h) = self.handle(w) {
                        h.close();
                    }
                }
                self.close();
            }
            Act::Pin(id) => {
                let mut pins = self.st.pins();
                toggle(&mut pins, id);
                self.st.cfg.bar.pins = Some(pins);
                self.st.order.clear();
                self.st.arrange();
                self.st.save_config();
                self.back();
            }
            Act::PinStart(id) => {
                let mut pins = self.st.cfg.bar.start_pins.clone().unwrap_or_else(|| self.st.pins());
                toggle(&mut pins, id);
                self.st.cfg.bar.start_pins = Some(pins);
                self.st.save_config();
                self.back();
            }
            Act::Result(i) => {
                if let Some(h) = self.st.hits.get(i).cloned() {
                    match h.act {
                        Act::None => {}
                        Act::Session(_) | Act::Launch(_) => self.act(h.act),
                        other => {
                            self.act(other);
                            self.close();
                        }
                    }
                }
            }
            Act::Player(what) => {
                if let Some(t) = &self.st.track {
                    self.bus.player(t, what);
                }
            }
            // Sliders follow the pointer, see `slid`.
            Act::Slide(_) => {}
            Act::Mute => self.ask(Ask::Mute),
            Act::MuteMic => self.ask(Ask::MuteMic),
            Act::Device(id) => self.ask(Ask::Use(id)),
            Act::Buffer(n) => self.ask(Ask::Buffer(n)),
            Act::Quiet => {
                self.st.cfg.alerts.do_not_disturb ^= true;
                self.st.save_config();
                self.touch();
            }
            Act::Dark => {
                self.st.cfg.look.theme = if self.st.dark() { Theme::Light } else { Theme::Dark };
                self.st.restyle();
                self.st.save_config();
                self.touch();
            }
            Act::Timer(secs) => {
                self.st.start_timer(secs, false);
                self.touch();
            }
            Act::Focus => {
                self.st.start_timer(self.st.cfg.home.focus_minutes * 60, true);
                self.touch();
            }
            Act::Pause => {
                self.st.pause_timer();
                self.touch();
            }
            Act::StopTimer => {
                self.st.stop_timer();
                self.touch();
            }
            Act::Tab(t) => {
                self.st.tab = t;
                self.scroll_up();
            }
            Act::Check(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.keep_todos();
            }
            Act::DeleteTodo(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.keep_todos();
            }
            Act::Note(id) => {
                let Some(n) = self.st.notes.iter().find(|n| n.id == id).cloned() else { return };
                // The program that sent it often does not come forward by itself.
                let window = self.st.wins.iter().find(|w| self.st.app_name(&self.st.task_id(w)).eq_ignore_ascii_case(&n.app)).map(|w| w.id);
                self.bus.answer(id, n.actions.iter().any(|a| a.0 == "default").then(|| "default".into()));
                if let Some(w) = window {
                    self.activate(w);
                }
                self.st.forget_note(id);
                self.close();
            }
            Act::Answer(id, key) => {
                self.bus.answer(id, Some(key));
                self.st.forget_note(id);
                self.touch();
            }
            Act::Dismiss(id) => {
                self.bus.answer(id, None);
                self.st.forget_note(id);
                self.touch();
            }
            Act::DismissAll => {
                for n in std::mem::take(&mut self.st.notes) {
                    self.bus.answer(n.id, None);
                    self.st.forget_note(n.id);
                }
                self.scroll_up();
            }
            Act::Day(d) => {
                self.st.day = d;
                self.touch();
            }
            Act::Page(n) => {
                self.st.day = self.st.day.add(n as i64 * 7);
                self.touch();
            }
            Act::DeleteEvent(i) => {
                if i < self.st.events.len() {
                    self.st.events.remove(i);
                }
                self.st.save("events.json", &self.st.events);
                self.touch();
            }
            Act::Session(s) => {
                self.close();
                self.session(s);
            }
            Act::Tray(key) => self.bus.tray_click(&key),
            Act::TrayMenu(key) => {
                if self.is_open(&What::Menu(Menu::Tray(key.clone()))) {
                    self.close();
                } else if !self.bus.tray_menu(&key) {
                    self.bus.tray_click(&key);
                }
            }
            Act::TrayChoose(key, id) => {
                self.bus.tray_choose(&key, id);
                self.close();
            }
            Act::ShowDesktop => self.show_desktop(),
            Act::Url(u) => {
                let done = apps::open(&u);
                self.complain(done);
                self.close();
            }
            Act::Network => {
                let done = apps::start_first(&[&["nm-connection-editor"], &["plasma-open-settings", "kcm_networkmanagement"], &["gnome-control-center", "network"], &["foot", "nmtui"]]);
                self.complain(done);
                self.close();
            }
            Act::Field(f) => {
                self.st.field = Some(f);
                let t = self.st.drafts.entry(f).or_default();
                t.go(smooth_core::edit::Move::End, false);
                self.touch();
            }
        }
    }
    fn toggle(&mut self, w: What) {
        if self.is_open(&w) {
            self.close();
        } else {
            self.open(w);
        }
    }
    /// A menu that was opened from Start leads back there.
    fn back(&mut self) {
        match self.panel.as_ref().and_then(|p| p.back.clone()) {
            Some(w) => self.open(w),
            None => self.close(),
        }
    }
    fn scroll_up(&mut self) {
        if let Some(p) = &mut self.panel {
            (p.scroll, p.focus) = (0.0, None);
        }
        self.touch();
    }
    /// Says in the pill what went wrong.
    fn complain(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            eprintln!("smooth: {e}");
            self.st.flash(Flash::Words(e), 6.0);
            self.touch();
        }
    }
    fn keep_todos(&mut self) {
        self.st.save("todos.json", &self.st.todos);
        self.touch();
    }

    pub fn slid(&mut self, s: Slide, v: f32) {
        match s {
            Slide::Volume => {
                if let Some(sound) = &mut self.st.sound {
                    if sound.muted && v > 0.0 {
                        let _ = self.sound.send(Ask::Mute);
                    }
                    (sound.volume, sound.muted) = (v, false);
                    let _ = self.sound.send(Ask::Set(v));
                }
            }
            Slide::Brightness => self.brighten(v),
            Slide::Track => {
                if let Some(t) = &mut self.st.track {
                    let to = v as f64 * t.length;
                    self.bus.seek(t, to);
                    (t.position, t.at) = (to, std::time::Instant::now());
                }
            }
        }
        self.touch();
    }
    fn brighten(&mut self, v: f32) {
        if let Some(l) = &mut self.st.light {
            // Never quite dark: finding the slider again would be hard.
            l.level = v.clamp(0.02, 1.0);
            self.bus.brightness(l.name.clone(), (l.level * l.max as f32).round() as u32);
        }
    }

    // ---- Programs and windows ----

    fn launch(&mut self, id: &str) {
        let done = match self.st.app(id) {
            Some(a) => apps::launch(a),
            None => Err(format!("{id}: not installed")),
        };
        self.complain(done);
    }
    fn handle(&self, id: u32) -> Option<&crate::tops::Handle> {
        self.tops.iter().find(|t| t.id == id)?.handle.as_ref()
    }
    fn activate(&self, id: u32) {
        if let (Some(h), Some(seat)) = (self.handle(id), &self.seat) {
            h.unset_minimized();
            h.activate(seat);
        }
    }
    fn windows_of(&self, id: &str) -> Vec<u32> {
        self.st.tasks.iter().find(|t| t.id == id).map(|t| t.windows.iter().map(|w| *w as u32).collect()).unwrap_or_default()
    }
    /// Like on a taskbar: start it, bring it forward, go through its windows, or put the only one away.
    fn task(&mut self, id: &str) {
        let windows = self.windows_of(id);
        match (&windows[..], windows.iter().position(|w| self.st.window(*w as isize).is_some_and(|w| w.active))) {
            ([], _) => self.launch(id),
            ([one], Some(_)) => {
                if let Some(h) = self.handle(*one) {
                    h.set_minimized();
                }
            }
            (all, Some(i)) => self.activate(all[(i + 1) % all.len()]),
            (all, None) => {
                let all: Vec<isize> = all.iter().map(|w| *w as isize).collect();
                if let Some(w) = tasks::to_show(&all, 0) {
                    self.activate(w as u32);
                }
            }
        }
    }
    fn show_desktop(&mut self) {
        let open: Vec<u32> = self.st.wins.iter().filter(|w| !w.minimised).map(|w| w.id).collect();
        if open.is_empty() {
            for id in std::mem::take(&mut self.st.away) {
                self.activate(id);
            }
        } else {
            for id in &open {
                if let Some(h) = self.handle(*id) {
                    h.set_minimized();
                }
            }
            self.st.away = open;
        }
        self.close();
    }
    fn session(&mut self, s: Session) {
        const LOCK: &[&str] = &["swaylock", "-f"];
        let done = match s {
            Session::Lock => apps::start_first(&[LOCK, &["loginctl", "lock-session"]]),
            // Locked before it sleeps, not when it has woken up and shown everything.
            Session::Sleep => apps::start_first(&[&["sh", "-c", "command -v swaylock >/dev/null && swaylock -f; systemctl suspend"]]),
            Session::SignOut if std::env::var_os("LABWC_PID").is_some() => apps::start_first(&[&["labwc", "--exit"]]),
            Session::SignOut => apps::start_first(&[&["sh", "-c", "loginctl terminate-session \"${XDG_SESSION_ID:-$(loginctl show-user --value -p Display \"$USER\")}\""]]),
            Session::Restart => apps::start_first(&[&["systemctl", "reboot"]]),
            Session::ShutDown => apps::start_first(&[&["systemctl", "poweroff"]]),
        };
        self.complain(done);
    }

    // ---- Fields ----

    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        match f {
            Field::Search => self.act(Act::Result(self.st.selected)),
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    self.clear_field(f);
                    self.st.field = None;
                    self.act(Act::Timer(s));
                }
            }
            Field::Todo | Field::Event => {
                let today = self.st.today();
                // On another day's page a day has to be named only to mean a different one.
                let Some(e) = quickadd::parse(&text, today, if f == Field::Event { self.st.day } else { today }) else { return };
                if f == Field::Todo && e.minutes.is_none() {
                    self.st.todos.push(Todo { text: e.title, done: false, day: e.day });
                    self.keep_todos();
                } else {
                    self.st.events.push(OwnEvent { title: e.title, start: e.day.at(e.minutes.unwrap_or(0)) });
                    self.st.day = e.day;
                    self.st.save("events.json", &self.st.events);
                }
                self.clear_field(f);
            }
        }
    }

    // ---- Commands ----

    pub fn command(&mut self, c: &'static str) {
        // A key is pressed wherever the pointer happens to be.
        let over = std::mem::replace(&mut self.over, Over::Nothing);
        match c {
            "start" => self.toggle(What::Start),
            "home" => self.toggle(What::Home),
            "notifications" => {
                self.st.tab = Tab::Notes;
                self.toggle(What::Home);
            }
            "quick" => self.toggle(What::Quick),
            "power" => self.toggle(What::Menu(Menu::Power)),
            "close" => self.close(),
            "volume-up" => self.ask(Ask::Step(0.05)),
            "volume-down" => self.ask(Ask::Step(-0.05)),
            "mute" => self.ask(Ask::Mute),
            "mute-mic" => self.ask(Ask::MuteMic),
            "play" => self.act(Act::Player("PlayPause")),
            "next" => self.act(Act::Player("Next")),
            "previous" => self.act(Act::Player("Previous")),
            "brightness-up" | "brightness-down" => {
                if let Some(level) = self.st.light.as_ref().map(|l| l.level) {
                    self.brighten(level + if c == "brightness-up" { 0.05 } else { -0.05 });
                    self.st.flash(Flash::Brightness, 1.6);
                    self.touch();
                }
            }
            "quiet" => {
                self.act(Act::Quiet);
                let on = self.st.cfg.alerts.do_not_disturb;
                self.st.flash(Flash::Words(format!("{}: {}", tr("Quiet"), if on { tr("On") } else { tr("Off") })), 1.6);
            }
            "show-desktop" => self.show_desktop(),
            "reload" => self.reload(),
            "quit" => self.quit = true,
            _ => {}
        }
        if self.over == Over::Nothing && self.panel.is_none() {
            self.over = over;
        }
    }
}

fn toggle(list: &mut Vec<String>, id: String) {
    match list.iter().position(|p| *p == id) {
        Some(i) => drop(list.remove(i)),
        None => list.push(id),
    }
}
