//! Volume, outputs and the buffer of PipeWire, through its own small programs: `wpctl`, `pw-dump` and `pw-metadata`.
//!
//! Nothing of this is asked regularly. It is read at the start, after every change of ours and when a panel opens that shows it, so that
//! nothing wakes up while music is recorded. All of it runs on one thread, one after the other.
use serde_json::Value;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Sender};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub used: bool,
}

/// The buffer all programs share. A shorter one answers faster and is harder on the processor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock {
    pub rate: u32,
    pub quantum: u32,
    /// Somebody has fixed it, so no program can ask for another one.
    pub fixed: bool,
}
impl Clock {
    /// How long one buffer is, in milliseconds.
    pub fn latency(&self) -> f32 {
        self.quantum as f32 * 1000.0 / self.rate.max(1) as f32
    }
}
pub const BUFFERS: [u32; 5] = [64, 128, 256, 512, 1024];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    /// 0–1, and up to 1.5 when another program has set it so.
    pub volume: f32,
    pub muted: bool,
    pub mic_muted: bool,
    pub devices: Vec<Device>,
    pub clock: Option<Clock>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Read,
    /// To this volume.
    Set(f32),
    /// By that much. The pill shows the result.
    Step(f32),
    Mute,
    MuteMic,
    Use(u32),
    /// 0 leaves the choice to the programs.
    Buffer(u32),
}

/// `Volume: 0.45 [MUTED]`.
fn volume(text: &str) -> Option<(f32, bool)> {
    let rest = text.trim().strip_prefix("Volume:")?.trim();
    let v = rest.split_whitespace().next()?.replace(',', ".").parse::<f32>().ok()?;
    Some((v.clamp(0.0, 1.5), rest.contains("[MUTED]")))
}

/// Outputs and the clock, from what `pw-dump` writes.
fn dump(text: &str) -> (Vec<Device>, Option<Clock>) {
    let Ok(Value::Array(all)) = serde_json::from_str::<Value>(text) else { return (vec![], None) };
    let mut chosen = String::new();
    let mut settings = [0u32; 4];
    for o in &all {
        for m in o["metadata"].as_array().into_iter().flatten() {
            let v = &m["value"];
            let number = || v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0) as u32;
            match m["key"].as_str().unwrap_or_default() {
                "default.audio.sink" => chosen = v["name"].as_str().unwrap_or_default().to_string(),
                "clock.rate" => settings[0] = number(),
                "clock.quantum" => settings[1] = number(),
                "clock.force-rate" => settings[2] = number(),
                "clock.force-quantum" => settings[3] = number(),
                _ => {}
            }
        }
    }
    let sinks = all.iter().filter(|o| o["info"]["props"]["media.class"] == "Audio/Sink").filter_map(|o| {
        let p = &o["info"]["props"];
        let node = p["node.name"].as_str().unwrap_or_default();
        let name = ["node.description", "node.nick"].iter().find_map(|k| p[*k].as_str().filter(|s| !s.is_empty())).unwrap_or(node);
        Some(Device { id: o["id"].as_u64()? as u32, name: name.into(), used: !chosen.is_empty() && node == chosen })
    });
    let [rate, quantum, forced_rate, forced] = settings;
    let or = |a: u32, b: u32| if a > 0 { a } else { b };
    let clock = (rate > 0 && quantum > 0).then(|| Clock { rate: or(forced_rate, rate), quantum: or(forced, quantum), fixed: forced > 0 });
    (sinks.collect(), clock)
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

const OUT: &str = "@DEFAULT_AUDIO_SINK@";
const MIC: &str = "@DEFAULT_AUDIO_SOURCE@";

/// `None` when there is no PipeWire, as with a plain JACK server.
fn read(old: &Option<Sound>, all: bool) -> Option<Sound> {
    let level = run("wpctl", &["get-volume", OUT]).and_then(|t| volume(&t));
    let mic = run("wpctl", &["get-volume", MIC]).and_then(|t| volume(&t));
    let (devices, clock) = match old {
        Some(s) if !all => (s.devices.clone(), s.clock),
        _ => dump(&run("pw-dump", &["--no-colors"]).unwrap_or_default()),
    };
    if level.is_none() && clock.is_none() {
        return None;
    }
    let (volume, muted) = level.unwrap_or_default();
    Some(Sound { volume, muted, mic_muted: mic.is_some_and(|m| m.1), devices, clock })
}

fn act(ask: Ask) {
    let level = |v: f32| format!("{:.0}%", v.clamp(0.0, 1.0) * 100.0);
    match ask {
        Ask::Read => None,
        Ask::Set(v) => run("wpctl", &["set-volume", OUT, &level(v)]),
        Ask::Step(v) => {
            run("wpctl", &["set-mute", OUT, "0"]);
            run("wpctl", &["set-volume", "--limit", "1.0", OUT, &format!("{}{}", level(v.abs()), if v < 0.0 { '-' } else { '+' })])
        }
        Ask::Mute => run("wpctl", &["set-mute", OUT, "toggle"]),
        Ask::MuteMic => run("wpctl", &["set-mute", MIC, "toggle"]),
        Ask::Use(id) => run("wpctl", &["set-default", &id.to_string()]),
        Ask::Buffer(n) => run("pw-metadata", &["-n", "settings", "0", "clock.force-quantum", &n.to_string()]),
    };
}

/// Starts the thread. `done` gets the state after each request, and whether the pill should tell it.
pub fn worker(done: impl Fn(Option<Sound>, bool) + Send + 'static) -> Sender<Ask> {
    let (ask, asked) = channel::<Ask>();
    std::thread::Builder::new()
        .name("sound".into())
        .spawn(move || {
            let mut state = None;
            while let Ok(first) = asked.recv() {
                // While a slider is dragged only the last place counts.
                let mut todo = vec![first];
                while let Ok(next) = asked.try_recv() {
                    if matches!((todo.last(), next), (Some(Ask::Set(_)), Ask::Set(_)) | (Some(Ask::Read), Ask::Read)) {
                        todo.pop();
                    }
                    todo.push(next);
                }
                let all = state.is_none() || todo.iter().any(|a| matches!(a, Ask::Read | Ask::Use(_) | Ask::Buffer(_)));
                let tell = todo.iter().any(|a| matches!(a, Ask::Step(_) | Ask::Mute | Ask::MuteMic));
                todo.into_iter().for_each(act);
                state = read(&state, all);
                done(state.clone(), tell);
            }
        })
        .map_err(|e| eprintln!("smooth: no thread for sound: {e}"))
        .ok();
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_wpctl_says() {
        assert_eq!(volume("Volume: 0.45 [MUTED]\n"), Some((0.45, true)));
        assert_eq!(volume("Volume: 1.00\n"), Some((1.0, false)));
        assert_eq!((volume(""), volume("Volume: loud")), (None, None));
    }
    #[test]
    fn outputs_and_the_buffer() {
        let text = r#"[
          {"id": 30, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "settings"}, "metadata": [
            {"subject": 0, "key": "clock.rate", "type": "", "value": 48000},
            {"subject": 0, "key": "clock.quantum", "type": "", "value": 128},
            {"subject": 0, "key": "clock.force-quantum", "type": "", "value": 0}]},
          {"id": 31, "metadata": [{"subject": 0, "key": "default.audio.sink", "type": "Spa:String:JSON", "value": {"name": "alsa.usb"}}]},
          {"id": 50, "info": {"props": {"media.class": "Audio/Sink", "node.name": "alsa.usb", "node.description": "Scarlett 2i2"}}},
          {"id": 51, "info": {"props": {"media.class": "Audio/Sink", "node.name": "alsa.hdmi"}}},
          {"id": 52, "info": {"props": {"media.class": "Audio/Source", "node.name": "mic"}}},
          {"id": 53, "info": null}]"#;
        let (d, c) = dump(text);
        assert_eq!(d, [Device { id: 50, name: "Scarlett 2i2".into(), used: true }, Device { id: 51, name: "alsa.hdmi".into(), used: false }]);
        let c = c.unwrap();
        assert_eq!((c, format!("{:.1}", c.latency())), (Clock { rate: 48000, quantum: 128, fixed: false }, "2.7".into()));
        let fixed = dump(&text.replace("quantum\", \"type\": \"\", \"value\": 0", "quantum\", \"type\": \"\", \"value\": 64")).1.unwrap();
        assert_eq!((fixed.quantum, fixed.fixed), (64, true));
        assert_eq!(dump("nonsense"), (vec![], None));
    }
}
