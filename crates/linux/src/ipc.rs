//! How `smooth msg …` reaches the program that runs. The compositor calls it for keys, because on Wayland no program may take keys itself.
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

/// What can be asked for, and what it does.
pub const COMMANDS: &[(&str, &str)] = &[
    ("start", "open or close Start and search"),
    ("home", "open or close the home panel"),
    ("notifications", "open the home panel at the notifications"),
    ("quick", "open or close quick settings"),
    ("power", "open or close the menu with lock, sleep, restart and shut down"),
    ("close", "close whatever is open"),
    ("volume-up", "raise the volume by 5 %"),
    ("volume-down", "lower the volume by 5 %"),
    ("mute", "mute or unmute the sound"),
    ("mute-mic", "mute or unmute the microphone"),
    ("play", "play or pause"),
    ("next", "next track"),
    ("previous", "previous track"),
    ("brightness-up", "raise the brightness by 5 %"),
    ("brightness-down", "lower the brightness by 5 %"),
    ("quiet", "do not disturb, on or off"),
    ("show-desktop", "minimise all windows, or bring them back"),
    ("reload", "read the settings file again"),
    ("quit", "end Smooth"),
];

/// One for each compositor, so that a session inside a session has its own.
pub fn path() -> Option<PathBuf> {
    let display = std::env::var("WAYLAND_DISPLAY").ok()?.replace('/', "-");
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(format!("smooth-{display}.sock")))
}

pub fn send(command: &str) -> Result<(), String> {
    let path = path().ok_or("WAYLAND_DISPLAY or XDG_RUNTIME_DIR is not set")?;
    let mut s = UnixStream::connect(&path).map_err(|e| format!("Smooth does not run here ({}: {e})", path.display()))?;
    let wait = Some(Duration::from_secs(5));
    s.set_read_timeout(wait).and_then(|()| s.set_write_timeout(wait)).and_then(|()| writeln!(s, "{command}")).map_err(|e| e.to_string())?;
    let mut answer = String::new();
    BufReader::new(s.take(1000)).read_line(&mut answer).map_err(|e| e.to_string())?;
    match answer.trim() {
        "ok" => Ok(()),
        "" => Err("no answer".into()),
        other => Err(other.into()),
    }
}

/// Listens on a thread of its own. `Err` when another copy already does.
pub fn listen(tell: impl Fn(&'static str) + Send + 'static) -> Result<(), String> {
    let path = path().ok_or("WAYLAND_DISPLAY or XDG_RUNTIME_DIR is not set")?;
    if UnixStream::connect(&path).is_ok() {
        return Err("Smooth is already running here".into());
    }
    // Left behind by one that was killed.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    std::thread::Builder::new()
        .name("ipc".into())
        .spawn(move || {
            for s in listener.incoming().flatten() {
                // Whoever connects and says nothing must not block the keys for good.
                let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
                let mut line = String::new();
                if BufReader::new((&s).take(200)).read_line(&mut line).is_err() {
                    continue;
                }
                let answer = match COMMANDS.iter().find(|c| c.0 == line.trim()) {
                    Some(c) => {
                        tell(c.0);
                        "ok"
                    }
                    None if line.is_empty() => continue,
                    None => "unknown command",
                };
                let _ = writeln!(&s, "{answer}");
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}
