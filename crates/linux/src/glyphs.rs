//! The line icons of the interface: 24 × 24, drawn as strokes, so that no icon font has to be installed.

pub const APPS: &str = r#"<g fill="currentColor" stroke="none"><circle cx="7" cy="7" r="3.4"/><circle cx="17" cy="7" r="3.4"/><circle cx="7" cy="17" r="3.4"/><circle cx="17" cy="17" r="3.4"/></g>"#;
pub const BACK: &str = r#"<path d="M15 5l-7 7 7 7"/>"#;
pub const BATTERY: &str = r#"<rect x="2" y="7" width="17" height="10" rx="2.5"/><path d="M22 10.5v3"/>"#;
pub const BELL: &str = r#"<path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15zM10 21h4"/>"#;
pub const CALENDAR: &str = r#"<rect x="4" y="5" width="16" height="15" rx="3"/><path d="M4 10h16M8 3v4M16 3v4"/>"#;
pub const CHECK: &str = r#"<path d="M5 12.5l4.5 4.5L19 7"/>"#;
pub const CHIP: &str = r#"<rect x="6" y="6" width="12" height="12" rx="2.5"/><path d="M9.5 2.5V6M14.5 2.5V6M9.5 18v3.5M14.5 18v3.5M2.5 9.5H6M2.5 14.5H6M18 9.5h3.5M18 14.5h3.5"/>"#;
pub const CLOSE: &str = r#"<path d="M6 6l12 12M18 6L6 18"/>"#;
pub const DISK: &str = r#"<rect x="3" y="7" width="18" height="10" rx="3"/><path d="M7 12h5M17 12h.01"/>"#;
pub const EQUALS: &str = r#"<path d="M6 9h12M6 15h12"/>"#;
pub const FORWARD: &str = r#"<path d="M9 5l7 7-7 7"/>"#;
pub const GLOBE: &str = r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3 3.6 6 3.6 9s-.6 6-3.6 9c-3-3-3.6-6-3.6-9S9 6 12 3z"/>"#;
pub const LOCK: &str = r#"<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8 10.5V7.5a4 4 0 0 1 8 0v3"/>"#;
pub const MEMORY: &str = r#"<rect x="2.5" y="7" width="19" height="9" rx="2"/><path d="M7 10v3M12 10v3M17 10v3M6 16v3M12 16v3M18 16v3"/>"#;
pub const MIC: &str = r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3"/>"#;
pub const MOON: &str = r#"<path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5z"/>"#;
pub const MUSIC: &str = r#"<circle cx="7" cy="18" r="3"/><circle cx="17" cy="16" r="3"/><path d="M10 18V6l10-2v12"/>"#;
pub const NEXT: &str = r#"<path d="M5 5.5v13l10-6.5z" fill="currentColor"/><path d="M19 5.5v13"/>"#;
pub const PAUSE: &str = r#"<g fill="currentColor" stroke="none"><rect x="6" y="5" width="4.2" height="14" rx="1.4"/><rect x="13.8" y="5" width="4.2" height="14" rx="1.4"/></g>"#;
pub const PIN: &str = r#"<path d="M9 4h6l-.8 6 3.3 3.5h-11L9.8 10zM12 13.5V21"/>"#;
pub const PLAY: &str = r#"<path d="M7 5v14l12-7z" fill="currentColor"/>"#;
pub const PLUS: &str = r#"<path d="M12 5v14M5 12h14"/>"#;
pub const POWER: &str = r#"<path d="M12 3v8M7 6.3a8 8 0 1 0 10 0"/>"#;
pub const PREVIOUS: &str = r#"<path d="M19 5.5v13L9 12z" fill="currentColor"/><path d="M5 5.5v13"/>"#;
pub const RESTART: &str = r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.3-5.4M19.5 3.5v4.5H15"/>"#;
pub const SEARCH: &str = r#"<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5L21 21"/>"#;
pub const SIGN_OUT: &str = r#"<path d="M14 4H7a2.5 2.5 0 0 0-2.5 2.5v11A2.5 2.5 0 0 0 7 20h7M10 12h11M17.5 8.5L21 12l-3.5 3.5"/>"#;
pub const SPEAKER: &str = r#"<path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM15.5 9a4.2 4.2 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11"/>"#;
pub const SPEAKER_OFF: &str = r#"<path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM16 9.5l5 5M21 9.5l-5 5"/>"#;
pub const SUN: &str = r#"<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M18.7 5.3l-1.4 1.4M6.7 17.3l-1.4 1.4"/>"#;
pub const TARGET: &str = r#"<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="4.5"/><circle cx="12" cy="12" r=".8"/>"#;
pub const TIMER: &str = r#"<circle cx="12" cy="13.5" r="7.5"/><path d="M12 9.5v4l2.5 1.5M9.5 2.5h5"/>"#;
pub const TRASH: &str = r#"<path d="M4.5 7h15M9 7V4.5h6V7M6.5 7l1 13h9l1-13"/>"#;
pub const WIFI: &str = r#"<path d="M2.5 9.5a14 14 0 0 1 19 0M5.7 13a9.3 9.3 0 0 1 12.6 0M8.9 16.4a4.7 4.7 0 0 1 6.2 0M12 19.8h.01"/>"#;
pub const WINDOW: &str = r#"<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M3.5 9.5h17"/>"#;
pub const WIRED: &str =
    r#"<rect x="9" y="3" width="6" height="5" rx="1.5"/><rect x="3" y="16" width="6" height="5" rx="1.5"/><rect x="15" y="16" width="6" height="5" rx="1.5"/><path d="M12 8v4M6 16v-4h12v4"/>"#;

/// The picture with everything around it that makes it an SVG file.
pub fn svg(body: &str, colour: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="{colour}" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
        body.replace("currentColor", colour)
    )
}
