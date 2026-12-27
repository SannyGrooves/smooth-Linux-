//! What the kernel says about this computer: load, memory, disk, network, battery, brightness, and the time.
use std::path::Path;

/// Seconds since 1970 on the user's own clock.
pub fn local_now() -> i64 {
    // SAFETY: `tm` is plain data that `localtime_r` fills in; both pointers live as long as the call.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return now;
        }
        now + tm.tm_gmtoff
    }
}
pub fn utc_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// `(busy, all)` from the first line of `/proc/stat`.
fn cpu(text: &str) -> Option<(u64, u64)> {
    let v: Vec<u64> = text.lines().next()?.strip_prefix("cpu ")?.split_whitespace().take(8).filter_map(|n| n.parse().ok()).collect();
    if v.len() < 5 {
        return None;
    }
    let all = v.iter().sum::<u64>();
    // Idle, and waiting for a disk.
    Some((all - v[3] - v[4], all))
}
/// `(used, all)` in bytes from `/proc/meminfo`.
fn memory(text: &str) -> Option<(u64, u64)> {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.trim().split(' ').next()?.parse::<u64>().ok());
    let all = get("MemTotal:")?;
    Some((all.saturating_sub(get("MemAvailable:")?) * 1024, all * 1024))
}
/// Bytes received and sent by everything that is not only inside this computer, from `/proc/net/dev`.
fn traffic(text: &str) -> (u64, u64) {
    let inside = |n: &str| ["lo", "docker", "veth", "br-", "virbr", "tun", "tap", "wg", "podman"].iter().any(|p| n.starts_with(p));
    let mut sum = (0, 0);
    for line in text.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':').filter(|l| !inside(l.0.trim())) else { continue };
        let _ = name;
        let v: Vec<u64> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        if v.len() > 8 {
            sum = (sum.0 + v[0], sum.1 + v[8]);
        }
    }
    sum
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// 0–1.
    pub cpu: f32,
    /// The last ones, oldest first.
    pub history: Vec<f32>,
    pub memory: (u64, u64),
    /// Free and all, of the disk the system is on.
    pub disk: (u64, u64),
    /// Bytes per second.
    pub down: u64,
    pub up: u64,
}

/// Keeps the last counters, as the load is the difference between two readings.
#[derive(Default)]
pub struct Meter {
    cpu: Option<(u64, u64)>,
    net: Option<((u64, u64), std::time::Instant)>,
    pub stats: Stats,
}
const HISTORY: usize = 24;

impl Meter {
    pub fn read(&mut self) {
        let file = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        if let Some(now) = cpu(&file("/proc/stat")) {
            if let Some(old) = self.cpu.replace(now) {
                let all = now.1.saturating_sub(old.1).max(1);
                self.stats.cpu = (now.0.saturating_sub(old.0) as f32 / all as f32).clamp(0.0, 1.0);
                self.stats.history.push(self.stats.cpu);
                let extra = self.stats.history.len().saturating_sub(HISTORY);
                self.stats.history.drain(..extra);
            }
        }
        self.stats.memory = memory(&file("/proc/meminfo")).unwrap_or_default();
        self.stats.disk = disk("/");
        let (net, now) = (traffic(&file("/proc/net/dev")), std::time::Instant::now());
        if let Some((old, at)) = self.net.replace((net, now)) {
            let s = (now - at).as_secs_f64().max(0.1);
            let rate = |a: u64, b: u64| (a.saturating_sub(b) as f64 / s) as u64;
            (self.stats.down, self.stats.up) = (rate(net.0, old.0), rate(net.1, old.1));
        }
    }
}

fn disk(path: &str) -> (u64, u64) {
    let Ok(path) = std::ffi::CString::new(path) else { return (0, 0) };
    // SAFETY: `statvfs` only writes into the struct it is given, and the path ends with a zero.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut s) != 0 {
            return (0, 0);
        }
        (s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64)
    }
}

/// `1.5 GB`, `320 MB`, `12 KB`.
pub fn bytes(n: u64) -> String {
    let f = n as f64;
    match n {
        n if n >= 10_000_000_000 => format!("{:.0} GB", f / (1u64 << 30) as f64),
        n if n >= 1 << 30 => format!("{:.1} GB", f / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.0} MB", f / (1u64 << 20) as f64),
        _ => format!("{} KB", n >> 10),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Battery {
    pub percent: u32,
    pub charging: bool,
}
pub fn battery(root: &Path) -> Option<Battery> {
    let read = |d: &Path, f: &str| std::fs::read_to_string(d.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    // A mouse has a battery as well. Its scope is the device.
    let d = std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).find(|d| read(d, "type") == "Battery" && read(d, "scope") != "Device")?;
    let percent = read(&d, "capacity").parse::<u32>().ok()?.min(100);
    Some(Battery { percent, charging: matches!(read(&d, "status").as_str(), "Charging" | "Full" | "Not charging") })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Backlight {
    pub name: String,
    pub max: u32,
    /// 0–1.
    pub level: f32,
}
pub fn backlight(root: &Path) -> Option<Backlight> {
    let mut all: Vec<_> = std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).collect();
    all.sort();
    all.into_iter().find_map(|d| {
        let num = |f: &str| std::fs::read_to_string(d.join(f)).ok()?.trim().parse::<u32>().ok();
        let max = num("max_brightness").filter(|m| *m > 0)?;
        Some(Backlight { name: d.file_name()?.to_string_lossy().into_owned(), max, level: (num("brightness")? as f32 / max as f32).min(1.0) })
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Net {
    pub online: bool,
    pub wireless: bool,
    pub name: String,
}
/// The connection that leads outside, from the table of routes.
pub fn net() -> Net {
    let route = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    let Some(name) = gateway(&route) else { return Net::default() };
    Net { online: true, wireless: Path::new("/sys/class/net").join(name).join("wireless").exists(), name: name.into() }
}
fn gateway(route: &str) -> Option<&str> {
    route
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| f.len() > 7 && f[1] == "00000000" && f[7] == "00000000")
        .min_by_key(|f| f[6].parse::<u32>().unwrap_or(u32::MAX))
        .map(|f| f[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_of_the_kernel() {
        assert_eq!(cpu("cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 1\n"), Some((150, 1000)));
        assert_eq!((cpu(""), cpu("cpu  1 2\n")), (None, None));
        assert_eq!(memory("MemTotal:       1000 kB\nMemFree: 1 kB\nMemAvailable:    400 kB\n"), Some((600 * 1024, 1000 * 1024)));
        assert_eq!(memory("MemTotal: 5 kB\n"), None);
        let dev = "Inter-|\n face |\n    lo: 9 0 0 0 0 0 0 0 9 0\n  eth0: 100 1 0 0 0 0 0 0 40 1\n wlan0:5 1 0 0 0 0 0 0 6 1\n";
        assert_eq!(traffic(dev), (105, 46));
    }
    #[test]
    fn the_way_out() {
        let table = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\nwlan0\t00000000\t0101A8C0\t3\t0\t0\t600\t00000000\neth0\t00000000\t0101A8C0\t3\t0\t0\t100\t00000000\neth0\t0001A8C0\t0\t1\t0\t0\t100\t00FFFFFF\n";
        assert_eq!((gateway(table), gateway("Iface\n")), (Some("eth0"), None));
    }
    #[test]
    fn sizes_are_short() {
        assert_eq!([bytes(5000), bytes(300 << 20), bytes(3 << 30), bytes(296 << 30)], ["4 KB", "300 MB", "3.0 GB", "296 GB"]);
    }
    #[test]
    fn a_mouse_is_not_the_battery() {
        let root = std::env::temp_dir().join(format!("smooth-power-{}", std::process::id()));
        for (d, files) in [("mouse", vec![("type", "Battery"), ("scope", "Device"), ("capacity", "3")]), ("BAT0", vec![("type", "Battery\n"), ("capacity", "78\n"), ("status", "Discharging\n")])] {
            std::fs::create_dir_all(root.join(d)).unwrap();
            files.iter().for_each(|(f, v)| std::fs::write(root.join(d).join(f), v).unwrap());
        }
        let b = battery(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(b, Some(Battery { percent: 78, charging: false }));
        assert_eq!(battery(Path::new("/no/such/folder")), None);
    }
}
