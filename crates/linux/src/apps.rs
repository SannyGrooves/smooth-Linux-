//! Installed programs, read from their `.desktop` files, and starting them.
use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The name of the file without `.desktop`, which is what a Wayland window calls itself.
    pub id: String,
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub terminal: bool,
    /// What its windows call themselves when that is not the id: programs under Xwayland and Wine.
    pub class: String,
    /// Started in another folder than the home folder.
    pub dir: String,
    /// More words it is found by.
    pub words: String,
}

/// Reads one file. `None` for what is not a program or does not want to be listed. `languages` are such as `pt_BR`, `pt`.
pub fn parse(id: &str, text: &str, languages: &[String], desktops: &[String]) -> Option<App> {
    let mut keys: HashMap<&str, &str> = HashMap::new();
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
        } else if let Some((k, v)) = line.split_once('=').filter(|_| inside && !line.starts_with('#')) {
            keys.entry(k.trim()).or_insert(v.trim());
        }
    }
    let get = |k: &str| keys.get(k).copied().unwrap_or_default();
    let own = |k: &str| languages.iter().find_map(|l| keys.get(format!("{k}[{l}]").as_str()).copied()).unwrap_or(get(k));
    let among = |k: &str| get(k).split(';').any(|d| desktops.iter().any(|x| x.eq_ignore_ascii_case(d)));
    let hidden = get("Hidden") == "true" || get("NoDisplay") == "true" || (keys.contains_key("OnlyShowIn") && !among("OnlyShowIn")) || among("NotShowIn");
    if hidden || get("Type") != "Application" || get("Exec").is_empty() || get("Name").is_empty() {
        return None;
    }
    let try_exec = get("TryExec");
    if !try_exec.is_empty() && find_program(try_exec).is_none() {
        return None;
    }
    Some(App {
        id: id.into(),
        name: unescape(own("Name")),
        exec: unescape(get("Exec")),
        icon: get("Icon").into(),
        terminal: get("Terminal") == "true",
        class: get("StartupWMClass").into(),
        dir: get("Path").into(),
        words: format!("{} {}", own("GenericName"), own("Keywords").replace(';', " ")),
    })
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') | None => out.push('\\'),
                Some(other) => out.extend(['\\', other]),
            },
            c => out.push(c),
        }
    }
    out
}

/// The words of an `Exec` line, without the places for files. `None` when it is broken.
pub fn words(app: &App) -> Option<Vec<String>> {
    let (mut out, mut word, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut chars = app.exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if quoted => word.extend(chars.next()),
            ' ' | '\t' if !quoted => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                any = false;
            }
            '%' => match chars.next() {
                Some('%') => word.push('%'),
                Some('c') => word.push_str(&app.name),
                Some('i') if !app.icon.is_empty() => {
                    out.push("--icon".into());
                    word.push_str(&app.icon);
                }
                // Files, addresses and what is no longer in use: nothing is opened with it.
                Some(_) => {}
                None => return None,
            },
            c => word.push(c),
        }
    }
    if quoted {
        return None;
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    (!out.is_empty()).then_some(out)
}

/// `$XDG_DATA_HOME` and `$XDG_DATA_DIRS`, the user's own first.
pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".local/share"));
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(home).chain(dirs.split(':').filter(|d| !d.is_empty()).map(PathBuf::from)).collect()
}
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

/// Every program that wants to be listed, by name. A file in a folder that comes earlier hides one of the same name.
pub fn list(dirs: &[PathBuf], languages: &[String]) -> Vec<App> {
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').filter(|d| !d.is_empty()).map(String::from).collect();
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for dir in dirs {
        let root = dir.join("applications");
        let mut files = vec![];
        collect(&root, 0, &mut files);
        for file in files {
            let Ok(rest) = file.strip_prefix(&root) else { continue };
            let id = rest.with_extension("").to_string_lossy().replace('/', "-");
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(app) = std::fs::read(&file).ok().and_then(|b| parse(&id, &String::from_utf8_lossy(&b), languages, &desktops)) {
                out.push(app);
            }
        }
    }
    out.sort_by_cached_key(|a: &App| a.name.to_lowercase());
    out
}
fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_some_and(|e| e == "desktop") {
            out.push(path);
        } else if depth < 3 && path.is_dir() {
            collect(&path, depth + 1, out);
        }
    }
}

/// Which app a window belongs to, by what it calls itself.
pub fn owner<'a>(app_id: &str, apps: &'a [App]) -> Option<&'a App> {
    if app_id.is_empty() {
        return None;
    }
    let same = |a: &str, b: &str| !a.is_empty() && a.eq_ignore_ascii_case(b);
    let by = |f: &dyn Fn(&App) -> bool| apps.iter().find(|a| f(a));
    by(&|a| same(&a.id, app_id))
        .or_else(|| by(&|a| same(&a.class, app_id)))
        // `org.gnome.Nautilus` and `nautilus`, in either direction.
        .or_else(|| by(&|a| a.id.rsplit('.').next().is_some_and(|l| same(l, app_id))))
        .or_else(|| app_id.rsplit('.').next().filter(|l| *l != app_id && l.len() > 3 && !l.eq_ignore_ascii_case("exe")).and_then(|l| by(&|a| same(&a.id, l))))
}

pub fn find_program(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let runs = |p: &PathBuf| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    if name.contains('/') {
        return Some(PathBuf::from(name)).filter(runs);
    }
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(runs)
}

/// A terminal, with what goes between it and the command.
fn terminal() -> Option<Vec<String>> {
    let own = std::env::var("TERMINAL").unwrap_or_default();
    let known: [(&str, &[&str]); 8] =
        [("xdg-terminal-exec", &[]), (&own, &["-e"]), ("foot", &[]), ("ptyxis", &["--new-window", "--"]), ("konsole", &["-e"]), ("kgx", &["-e"]), ("alacritty", &["-e"]), ("xterm", &["-e"])];
    let (program, args) = known.iter().find(|(t, _)| !t.is_empty() && find_program(t).is_some())?;
    Some(std::iter::once(program).chain(args.iter()).map(|s| s.to_string()).collect())
}

pub fn launch(app: &App) -> Result<(), String> {
    let mut words = words(app).ok_or_else(|| format!("{}: the command cannot be read: {}", app.id, app.exec))?;
    if app.terminal {
        words = terminal().ok_or("no terminal was found")?.into_iter().chain(words).collect();
    }
    let dir = if app.dir.is_empty() { home() } else { PathBuf::from(&app.dir) };
    start(&words, &dir)
}

/// Opens an address or a file with the program that is meant for it.
pub fn open(what: &str) -> Result<(), String> {
    start(&["xdg-open".to_string(), what.to_string()], &home())
}
/// The first of these programs that is there.
pub fn start_first(choices: &[&[&str]]) -> Result<(), String> {
    let words = choices.iter().find(|c| find_program(c[0]).is_some()).ok_or_else(|| format!("none of these is installed: {}", choices.iter().map(|c| c[0]).collect::<Vec<_>>().join(", ")))?;
    start(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>(), &home())
}

/// Starts a program that has nothing to do with us from then on. systemd gives it a scope of its own: when Smooth is
/// restarted, or dies, a recording in a program that was started from it goes on.
fn start(words: &[String], dir: &Path) -> Result<(), String> {
    let program = find_program(&words[0]).ok_or_else(|| format!("{} is not installed", words[0]))?;
    let mut cmd = match find_program("systemd-run").filter(|_| has_user_manager()) {
        Some(run) => {
            let mut c = Command::new(run);
            c.args(["--user", "--scope", "--collect", "--quiet", "--slice=app.slice", "--"]).arg(&program);
            c
        }
        None => Command::new(&program),
    };
    cmd.args(&words[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if dir.is_dir() {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", words[0]))?;
    // Somebody has to take note of its end, or it stays in the list of processes.
    std::thread::spawn(move || child.wait());
    Ok(())
}
fn has_user_manager() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(&d).join("systemd/private").exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAPER: &str = "[Desktop Entry]\nType=Application\nName=REAPER\nName[pl]=Żniwiarz\nExec=\"/opt/my apps/reaper\" --name %c %F\nIcon=cockos-reaper\nStartupWMClass=REAPER.exe\nKeywords=daw;audio;\n[Desktop Action New]\nName=Other\nExec=no\n";

    fn read(text: &str) -> Option<App> {
        parse("cockos-reaper", text, &[], &["labwc".into()])
    }

    #[test]
    fn a_program_and_its_command() {
        let app = read(REAPER).unwrap();
        assert_eq!((app.name.as_str(), app.icon.as_str(), app.class.as_str()), ("REAPER", "cockos-reaper", "REAPER.exe"));
        assert_eq!(words(&app).unwrap(), ["/opt/my apps/reaper", "--name", "REAPER"]);
        assert_eq!(parse("r", REAPER, &["pl_PL".into(), "pl".into()], &[]).unwrap().name, "Żniwiarz");
    }
    #[test]
    fn commands_with_odd_signs() {
        let cmd = |exec: &str| words(&App { exec: exec.into(), ..App::default() });
        assert_eq!(cmd(r#"sh -c "echo \"a b\" 100%%""#).unwrap(), ["sh", "-c", "echo \"a b\" 100%"]);
        assert_eq!(cmd(r#"a "" b"#).unwrap(), ["a", "", "b"]);
        assert_eq!((cmd("a \"b"), cmd("  "), cmd("a %")), (None, None, None));
    }
    #[test]
    fn what_does_not_want_to_be_listed() {
        assert!(read(&REAPER.replace("Icon=", "NoDisplay=true\nIcon=")).is_none());
        assert!(read(&REAPER.replace("Icon=", "OnlyShowIn=GNOME;KDE;\nIcon=")).is_none());
        assert!(read(&REAPER.replace("Icon=", "OnlyShowIn=GNOME;labwc;\nIcon=")).is_some());
        assert!(read(&REAPER.replace("Icon=", "TryExec=/no/such/program\nIcon=")).is_none());
        assert!(read("").is_none());
    }
    #[test]
    fn windows_find_their_app() {
        let app = |id: &str, class: &str| App { id: id.into(), class: class.into(), ..App::default() };
        let all = [app("org.gnome.Nautilus", ""), app("reaper", "REAPER.exe"), app("ardour9", "Ardour")];
        let id = |w: &str| owner(w, &all).map(|a| a.id.as_str());
        assert_eq!(
            [id("org.gnome.Nautilus"), id("nautilus"), id("reaper.exe"), id("ardour"), id("com.cockos.Reaper")],
            [Some("org.gnome.Nautilus"), Some("org.gnome.Nautilus"), Some("reaper"), Some("ardour9"), Some("reaper")]
        );
        assert_eq!([id(""), id("live.exe")], [None, None]);
    }
    #[test]
    fn the_users_own_file_wins() {
        let dir = std::env::temp_dir().join(format!("smooth-apps-{}", std::process::id()));
        for (d, name) in [("own", "Mine"), ("system", "Theirs")] {
            std::fs::create_dir_all(dir.join(d).join("applications/kde")).unwrap();
            std::fs::write(dir.join(d).join("applications/kde/x.desktop"), format!("[Desktop Entry]\nType=Application\nName={name}\nExec=x\n")).unwrap();
        }
        let all = list(&[dir.join("own"), dir.join("system")], &[]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(all.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect::<Vec<_>>(), [("kde-x", "Mine")]);
    }
}
