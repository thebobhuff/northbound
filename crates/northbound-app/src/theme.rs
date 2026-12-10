//! Theme system. Themes are TOML *data files* (see `themes/` at the project
//! root), never hardcoded: the four shipped themes are embedded as a fallback
//! and any `themes/*.toml` found next to the app / in the working directory /
//! in the macOS bundle Resources overrides or extends them. Switching is live.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Theme {
    pub name: String,
    /// "light" or "dark" — selects egui's base widget styling.
    pub base: String,
    pub background: String,
    pub panel: String,
    pub text: String,
    pub muted_text: String,
    pub accent: String,
    pub selection: String,
    pub unread_dot: String,
    pub warning: String,
}

pub fn hex(s: &str) -> egui::Color32 {
    let h = s.trim_start_matches('#');
    if h.len() == 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0);
        egui::Color32::from_rgb(r, g, b)
    } else {
        egui::Color32::GRAY
    }
}

const EMBEDDED: &[&str] = &[
    include_str!("../../../themes/light.toml"),
    include_str!("../../../themes/dark.toml"),
    include_str!("../../../themes/high-contrast.toml"),
    include_str!("../../../themes/warm.toml"),
];

/// Load embedded themes, then overlay any themes/*.toml found on disk
/// (working dir, next to the executable, macOS bundle Resources).
pub fn load_themes() -> Vec<Theme> {
    let mut themes: Vec<Theme> = EMBEDDED
        .iter()
        .filter_map(|s| toml::from_str::<Theme>(s).ok())
        .collect();
    let mut dirs = vec![std::path::PathBuf::from("themes")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("themes"));
            // .app bundle: Contents/MacOS/<bin> -> Contents/Resources/themes
            if let Some(contents) = dir.parent() {
                dirs.push(contents.join("Resources").join("themes"));
            }
        }
    }
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("toml") {
                    if let Ok(raw) = std::fs::read_to_string(&path) {
                        if let Ok(t) = toml::from_str::<Theme>(&raw) {
                            if let Some(existing) = themes.iter_mut().find(|x| x.name == t.name) {
                                *existing = t;
                            } else {
                                themes.push(t);
                            }
                        }
                    }
                }
            }
        }
    }
    themes
}

impl Theme {
    pub fn is_dark(&self) -> bool {
        self.base.eq_ignore_ascii_case("dark")
    }

    /// Build egui visuals from this theme and install them.
    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.is_dark() {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let bg = hex(&self.background);
        let panel = hex(&self.panel);
        let text = hex(&self.text);
        let accent = hex(&self.accent);
        v.panel_fill = panel;
        v.window_fill = panel;
        v.extreme_bg_color = bg;
        v.faint_bg_color = bg;
        v.override_text_color = Some(text);
        v.hyperlink_color = accent;
        v.selection.bg_fill = hex(&self.selection);
        v.selection.stroke = egui::Stroke::new(1.0, accent);
        v.widgets.noninteractive.bg_fill = panel;
        v.widgets.inactive.bg_fill = panel;
        ctx.set_visuals(v);
    }
}
