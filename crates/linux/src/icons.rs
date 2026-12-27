//! Pictures of programs, found by name in the icon themes. All of it runs on a thread of its own.
use crate::{apps, draw};
use resvg::tiny_skia::Pixmap;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};

#[derive(Clone, Debug, Default, PartialEq)]
struct Folder {
    path: PathBuf,
    size: u32,
    scalable: bool,
}

pub struct Themes {
    /// The chosen theme, those it falls back to, and `hicolor`, each with its folders.
    chain: Vec<Vec<Folder>>,
    loose: Vec<PathBuf>,
}

impl Themes {
    pub fn new(name: &str) -> Themes {
        let roots: Vec<PathBuf> = std::iter::once(apps::home().join(".icons")).chain(apps::data_dirs().into_iter().map(|d| d.join("icons"))).collect();
        let mut loose: Vec<PathBuf> = roots.clone();
        loose.extend(apps::data_dirs().into_iter().map(|d| d.join("pixmaps")));
        Themes { chain: chain(name, &roots), loose }
    }
    /// The file that fits best: the smallest one that is large enough, or else the largest.
    pub fn find(&self, icon: &str, px: u32) -> Option<PathBuf> {
        if icon.is_empty() {
            return None;
        }
        if icon.starts_with('/') {
            return Some(PathBuf::from(icon)).filter(|p| p.is_file());
        }
        // Some write the ending although they should not.
        let name = ["png", "svg", "xpm"].iter().find_map(|e| icon.strip_suffix(e)?.strip_suffix('.')).unwrap_or(icon);
        if name.contains('/') {
            return None;
        }
        let file = |dir: &Path| ["svg", "png"].iter().map(|e| dir.join(format!("{name}.{e}"))).find(|p| p.is_file());
        for theme in &self.chain {
            let mut fits: Vec<(&Folder, PathBuf)> = theme.iter().filter_map(|f| Some((f, file(&f.path)?))).collect();
            fits.sort_by_key(|(f, _)| {
                if f.scalable || f.size == px {
                    (0, 0)
                } else if f.size > px {
                    (1, f.size)
                } else {
                    (2, u32::MAX - f.size)
                }
            });
            if let Some((_, path)) = fits.into_iter().next() {
                return Some(path);
            }
        }
        self.loose.iter().find_map(|d| file(d))
    }
}

fn chain(name: &str, roots: &[PathBuf]) -> Vec<Vec<Folder>> {
    let mut names = vec![name.to_string()];
    let mut out = vec![];
    let mut i = 0;
    while i < names.len() {
        let theme = names[i].clone();
        i += 1;
        let Some(index) = roots.iter().map(|r| r.join(&theme).join("index.theme")).find(|p| p.is_file()).filter(|_| !theme.is_empty()) else { continue };
        let text = std::fs::read(index).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let (folders, parents) = index_of(&text);
        for p in parents {
            // A theme that names itself, or a circle of them, is walked once.
            if !names.contains(&p) && p != "hicolor" && names.len() < 16 {
                names.push(p);
            }
        }
        out.push(roots.iter().flat_map(|r| folders.iter().map(|f| Folder { path: r.join(&theme).join(&f.path), ..f.clone() })).filter(|f| f.path.is_dir()).collect());
        if i == names.len() && theme != "hicolor" {
            names.push("hicolor".into());
        }
    }
    if out.is_empty() && name != "hicolor" {
        return chain("hicolor", roots);
    }
    out
}

/// The folders of a theme for normal screens, and the themes it falls back to.
fn index_of(text: &str) -> (Vec<Folder>, Vec<String>) {
    let (mut folders, mut parents, mut section) = (vec![], vec![], String::new());
    let mut at: HashMap<String, Folder> = HashMap::new();
    for line in text.lines().map(str::trim) {
        if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = s.to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            if section == "Icon Theme" {
                match k {
                    "Inherits" => parents = v.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect(),
                    "Directories" | "ScaledDirectories" => folders.extend(v.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty())),
                    _ => {}
                }
            } else {
                let f = at.entry(section.clone()).or_default();
                match k {
                    "Size" => f.size = v.parse::<u32>().unwrap_or(0) * f.size.max(1),
                    // Counted in pixels, so 32 at twice the scale is as good as 64.
                    "Scale" => f.size = f.size.max(1) * v.parse::<u32>().unwrap_or(1),
                    "Type" => f.scalable = v == "Scalable",
                    _ => {}
                }
            }
        }
    }
    let folders = folders.into_iter().filter_map(|p| at.get(&p).map(|f| Folder { path: p.into(), ..f.clone() })).collect();
    (folders, parents)
}

/// The icon theme of the desktop: what the module or the user says, or else what GTK programs use.
pub fn theme() -> String {
    let own = std::env::var("SMOOTH_ICON_THEME").ok().filter(|t| !t.is_empty());
    own.or_else(|| {
        let config = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| apps::home().join(".config"));
        [config, "/etc/xdg".into(), "/etc".into()].iter().flat_map(|d| ["gtk-4.0", "gtk-3.0"].map(|g| d.join(g).join("settings.ini"))).find_map(|f| {
            let text = std::fs::read_to_string(f).ok()?;
            text.lines().find_map(|l| l.trim().strip_prefix("gtk-icon-theme-name")?.trim().strip_prefix('=').map(|v| v.trim().trim_matches('"').to_string()))
        })
    })
    .unwrap_or_else(|| "Adwaita".into())
}

/// A picture from a file, or `None` if it is not one we can read.
pub fn load(path: &Path, px: u32) -> Option<Pixmap> {
    // Nobody's icon is larger than this, and a cover or a wallpaper should not fill the memory either.
    if path.metadata().ok()?.len() > 32 << 20 {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        return draw::svg(&data, px);
    }
    draw::fit(decode(&data)?, px)
}
pub fn decode(data: &[u8]) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
}

pub type Key = (String, u32);

/// Starts the thread. What is sent to it comes back through `done`, also when there is no such picture.
pub fn worker(theme: String, done: impl Fn(Key, Option<Pixmap>) + Send + 'static) -> Sender<Key> {
    let (ask, asked) = channel::<Key>();
    std::thread::Builder::new()
        .name("icons".into())
        .spawn(move || {
            let themes = Themes::new(&theme);
            while let Ok(key) = asked.recv() {
                // A picture that breaks its reader must not take all others with it.
                let pic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| themes.find(&key.0, key.1).and_then(|p| load(&p, key.1)))).unwrap_or_default();
                done(key, pic);
            }
        })
        .map_err(|e| eprintln!("smooth: no thread for icons: {e}"))
        .ok();
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_lists_its_folders() {
        let (f, p) = index_of("[Icon Theme]\nInherits=a, hicolor\nDirectories=48/apps,scalable/apps,gone\n[48/apps]\nSize=48\nScale=2\n[scalable/apps]\nSize=16\nType=Scalable\n");
        assert_eq!(p, ["a", "hicolor"]);
        assert_eq!(f.iter().map(|f| (f.path.to_str().unwrap(), f.size, f.scalable)).collect::<Vec<_>>(), [("48/apps", 96, false), ("scalable/apps", 16, true)]);
    }
    #[test]
    fn the_best_size_and_the_fallback() {
        let root = std::env::temp_dir().join(format!("smooth-icons-{}", std::process::id()));
        let index = |n: &str, inherits: &str| {
            for s in [16, 32, 64] {
                std::fs::create_dir_all(root.join(format!("{n}/{s}"))).unwrap();
            }
            std::fs::write(root.join(n).join("index.theme"), format!("[Icon Theme]\nInherits={inherits}\nDirectories=16,32,64\n[16]\nSize=16\n[32]\nSize=32\n[64]\nSize=64\n")).unwrap();
        };
        // A circle, which must end.
        index("one", "two");
        index("two", "one");
        index("hicolor", "");
        for f in ["one/16/a.png", "one/32/a.png", "one/64/a.png", "two/16/b.png", "hicolor/64/c.png"] {
            std::fs::write(root.join(f), "").unwrap();
        }
        let t = Themes { chain: chain("one", std::slice::from_ref(&root)), loose: vec![] };
        let find = |n: &str, px| t.find(n, px).map(|p| p.strip_prefix(&root).unwrap().to_str().unwrap().to_string());
        let found = [find("a", 32), find("a", 40), find("a", 200), find("a.png", 16), find("b", 32), find("c", 32), find("../a", 32), find("d", 32)];
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found.map(|f| f.unwrap_or_default()), ["one/32/a.png", "one/64/a.png", "one/64/a.png", "one/16/a.png", "two/16/b.png", "hicolor/64/c.png", "", ""]);
    }
    #[test]
    fn a_broken_picture_is_none() {
        assert!(decode(b"not a picture").is_none());
        assert!(draw::svg(b"<svg", 16).is_none());
    }
}
