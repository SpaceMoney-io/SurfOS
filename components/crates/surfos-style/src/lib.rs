// SPDX-License-Identifier: Apache-2.0
//! Wardrobe loads the original SurfOS styles from the immutable
//! share tree and writes desktop configuration. It will not load a style
//! from a user's home directory.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

const ERAS: &[&str] = &[
    "1980s",
    "early-2000s",
    "late-2000s",
    "mid-2010s",
    "current-era",
];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StyleError {
    #[error("style is not one of the system styles")]
    Unknown,
    #[error("style manifest is invalid: {0}")]
    Invalid(String),
    #[error("style file is missing: {0}")]
    Missing(String),
    #[error("could not read a style file")]
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StyleManifest {
    pub id: String,
    pub display_name: String,
    pub era: String,
    pub summary: String,
    pub completeness: String,
    pub bar_edge: String,
    pub launch_align: String,
    pub panel_thickness: u16,
    pub corner_radius: u16,
    pub translucent: bool,
    pub color_scheme: String,
    pub plasma_theme: String,
    pub decoration_library: String,
    pub decoration_theme: String,
    pub icon_theme: String,
    pub cursor_theme: String,
    pub sound_theme: String,
    pub wallpaper: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigEdit {
    pub file: &'static str,
    pub group: &'static str,
    pub key: &'static str,
    pub value: String,
}

pub fn share_root_from_env() -> PathBuf {
    PathBuf::from("/usr/share")
}

pub fn load_style(share: &Path, id: &str) -> Result<StyleManifest, StyleError> {
    if !surfos_common::known_style(id) {
        return Err(StyleError::Unknown);
    }
    if id.contains('/') || id.contains("..") {
        return Err(StyleError::Unknown);
    }
    let path = share.join("surfos/styles").join(id).join("manifest.toml");
    let text = fs::read_to_string(&path).map_err(|_| StyleError::Io)?;
    let style: StyleManifest =
        toml::from_str(&text).map_err(|err| StyleError::Invalid(err.to_string()))?;
    validate(share, &style)?;
    Ok(style)
}

pub fn list_styles(share: &Path) -> Result<Vec<StyleManifest>, StyleError> {
    let mut styles = Vec::new();
    for id in surfos_common::STYLES {
        styles.push(load_style(share, id)?);
    }
    Ok(styles)
}

fn validate(share: &Path, style: &StyleManifest) -> Result<(), StyleError> {
    if !surfos_common::known_style(&style.id) {
        return Err(StyleError::Invalid("id".into()));
    }
    if !ERAS.contains(&style.era.as_str()) {
        return Err(StyleError::Invalid("era".into()));
    }
    if style.bar_edge != "bottom" {
        return Err(StyleError::Invalid("bar".into()));
    }
    if style.launch_align != "leading" && style.launch_align != "center" {
        return Err(StyleError::Invalid("align".into()));
    }
    if !(24..=80).contains(&style.panel_thickness) {
        return Err(StyleError::Invalid("thickness".into()));
    }
    if style.wallpaper.starts_with('/')
        || style.wallpaper.contains("..")
        || style.wallpaper.contains('\n')
    {
        return Err(StyleError::Invalid("wallpaper".into()));
    }
    require(
        share,
        &format!("color-schemes/{}.colors", style.color_scheme),
    )?;
    require(share, &style.wallpaper)?;
    require(
        share,
        &format!("plasma/desktoptheme/{}/metadata.json", style.plasma_theme),
    )?;
    require(share, &format!("icons/{}/index.theme", style.icon_theme))?;
    match style.completeness.as_str() {
        "full" => {
            require(
                share,
                &format!("icons/{}/cursors/left_ptr", style.cursor_theme),
            )?;
            require(
                share,
                &format!("sounds/{}/stereo/desktop-login.wav", style.sound_theme),
            )?;
            if style.decoration_library.contains("aurorae") {
                let theme_name = style
                    .decoration_theme
                    .rsplit("__")
                    .next()
                    .ok_or_else(|| StyleError::Invalid("decoration".into()))?;
                require(
                    share,
                    &format!("aurorae/themes/{theme_name}/metadata.desktop"),
                )?;
            }
        }
        "scaffold" => require(share, &format!("surfos/styles/{}/SCAFFOLD", style.id))?,
        _ => return Err(StyleError::Invalid("completeness".into())),
    }
    Ok(())
}

fn require(share: &Path, rel: &str) -> Result<(), StyleError> {
    let path = share.join(rel);
    if path.is_file() {
        Ok(())
    } else {
        Err(StyleError::Missing(rel.to_string()))
    }
}

pub fn config_edits(style: &StyleManifest) -> Vec<ConfigEdit> {
    vec![
        edit("kdeglobals", "General", "ColorScheme", &style.color_scheme),
        edit("kdeglobals", "Icons", "Theme", &style.icon_theme),
        edit(
            "kdeglobals",
            "General",
            "TerminalService",
            "org.surfos.Sounding.desktop",
        ),
        edit(
            "kwinrc",
            "org.kde.kdecoration2",
            "library",
            &style.decoration_library,
        ),
        edit(
            "kwinrc",
            "org.kde.kdecoration2",
            "theme",
            &style.decoration_theme,
        ),
        edit(
            "kwinrc",
            "org.kde.kdecoration3",
            "library",
            &style.decoration_library,
        ),
        edit(
            "kwinrc",
            "org.kde.kdecoration3",
            "theme",
            &style.decoration_theme,
        ),
        edit("plasmarc", "Theme", "name", &style.plasma_theme),
        edit("kcminputrc", "Mouse", "cursorTheme", &style.cursor_theme),
    ]
}

fn edit(file: &'static str, group: &'static str, key: &'static str, value: &str) -> ConfigEdit {
    ConfigEdit {
        file,
        group,
        key,
        value: value.to_string(),
    }
}

pub fn browser_style_marker(id: &str) -> Result<String, StyleError> {
    if !surfos_common::known_style(id) || id.contains('/') || id.contains("..") {
        return Err(StyleError::Unknown);
    }
    Ok(format!("{id}\n"))
}

pub fn wallpaper_uri(style: &StyleManifest) -> Result<String, StyleError> {
    if style.wallpaper.contains("..") || style.wallpaper.contains('\n') {
        return Err(StyleError::Invalid("wallpaper".into()));
    }
    Ok(format!("file:///usr/share/{}", style.wallpaper))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Section {
    name: String,
    lines: Vec<String>,
}

pub fn apply_edits(original: &str, edits: &[ConfigEdit]) -> String {
    let mut sections = parse_ini(original);
    for edit in edits {
        let section = if let Some(found) = sections.iter_mut().find(|s| s.name == edit.group) {
            found
        } else {
            sections.push(Section {
                name: edit.group.to_string(),
                lines: Vec::new(),
            });
            sections.last_mut().expect("just pushed")
        };
        let prefix = format!("{}=", edit.key);
        if let Some(line) = section
            .lines
            .iter_mut()
            .find(|line| line.starts_with(&prefix))
        {
            *line = format!("{}={}", edit.key, edit.value);
        } else {
            section.lines.push(format!("{}={}", edit.key, edit.value));
        }
    }
    render_ini(&sections)
}

fn parse_ini(original: &str) -> Vec<Section> {
    let mut sections = vec![Section {
        name: String::new(),
        lines: Vec::new(),
    }];
    for line in original.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
            sections.push(Section {
                name: trimmed[1..trimmed.len() - 1].to_string(),
                lines: Vec::new(),
            });
        } else if !trimmed.is_empty() {
            sections
                .last_mut()
                .expect("seed section")
                .lines
                .push(line.to_string());
        }
    }
    sections
}

fn render_ini(sections: &[Section]) -> String {
    let mut out = String::new();
    for section in sections {
        if section.name.is_empty() && section.lines.is_empty() {
            continue;
        }
        if !section.name.is_empty() {
            out.push('[');
            out.push_str(&section.name);
            out.push_str("]\n");
        }
        for line in &section.lines {
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

pub fn set_wallpaper_line(original: &str, uri: &str) -> String {
    let mut saw = false;
    let mut out = String::new();
    for line in original.lines() {
        if line.trim_start().starts_with("Image=") {
            out.push_str("Image=");
            out.push_str(uri);
            out.push('\n');
            saw = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !saw {
        out.push_str("\n[Wallpaper][org.kde.image][General]\nImage=");
        out.push_str(uri);
        out.push('\n');
    }
    out
}

pub fn repo_share() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../themes/share")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crest_is_full_and_drift_is_scaffold() {
        let share = repo_share();
        let crest = load_style(&share, "crest").unwrap();
        assert_eq!(crest.completeness, "full");
        assert_eq!(crest.era, "early-2000s");
        assert_eq!(crest.launch_align, "leading");
        let lumen = load_style(&share, "lumen").unwrap();
        assert_eq!(lumen.launch_align, "center");
        assert_eq!(lumen.completeness, "full");
        let drift = load_style(&share, "drift").unwrap();
        assert_eq!(drift.completeness, "scaffold");
        let keel = load_style(&share, "keel").unwrap();
        assert_eq!(keel.era, "mid-2010s");
        let nightwave = load_style(&share, "nightwave").unwrap();
        assert_eq!(nightwave.completeness, "full");
        assert_eq!(nightwave.era, "1980s");
        assert_eq!(nightwave.color_scheme, "SurfOSNightwave");
        assert_eq!(
            nightwave.decoration_theme,
            "__aurorae__svg__surfos-nightwave"
        );
        assert!(nightwave_text_meets_aa(&share));
        assert!(load_style(&share, "luna").is_err());
    }

    #[test]
    fn edits_preserve_unrelated_keys() {
        let share = repo_share();
        let crest = load_style(&share, "crest").unwrap();
        let edits: Vec<_> = config_edits(&crest)
            .into_iter()
            .filter(|edit| edit.file == "kdeglobals")
            .collect();
        let merged = apply_edits("[General]\nName=Keep\nColorScheme=Old\n", &edits);
        assert!(merged.contains("Name=Keep"));
        assert!(merged.contains("ColorScheme=SurfOSCrest"));
        assert!(!merged.contains("ColorScheme=Old"));
    }

    fn channel(value: f64) -> f64 {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    fn contrast(fg: (u8, u8, u8), bg: (u8, u8, u8)) -> f64 {
        let lum = |rgb: (u8, u8, u8)| {
            let r = channel(f64::from(rgb.0) / 255.0);
            let g = channel(f64::from(rgb.1) / 255.0);
            let b = channel(f64::from(rgb.2) / 255.0);
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let mut a = lum(fg);
        let mut b = lum(bg);
        if a < b {
            std::mem::swap(&mut a, &mut b);
        }
        (a + 0.05) / (b + 0.05)
    }

    fn color_of(text: &str, group: &str, key: &str) -> (u8, u8, u8) {
        let mut current = "";
        for line in text.lines() {
            let line = line.trim();
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
            {
                current = name;
            } else if current == group {
                if let Some(value) = line.strip_prefix(&format!("{key}=")) {
                    let mut parts = value.split(',');
                    let r = parts.next().unwrap().parse().unwrap();
                    let g = parts.next().unwrap().parse().unwrap();
                    let b = parts.next().unwrap().parse().unwrap();
                    return (r, g, b);
                }
            }
        }
        panic!("missing {group} {key}");
    }

    fn nightwave_text_meets_aa(share: &Path) -> bool {
        let text = fs::read_to_string(share.join("color-schemes/SurfOSNightwave.colors")).unwrap();
        let lower = text.to_ascii_lowercase();
        assert!(!lower.contains("miami"));
        assert!(!lower.contains("vice"));
        let pairs = [
            ("Colors:View", "ForegroundNormal", "BackgroundNormal"),
            ("Colors:View", "ForegroundNormal", "BackgroundAlternate"),
            ("Colors:View", "ForegroundLink", "BackgroundNormal"),
            ("Colors:View", "ForegroundNegative", "BackgroundNormal"),
            ("Colors:View", "ForegroundPositive", "BackgroundNormal"),
            ("Colors:View", "ForegroundNeutral", "BackgroundNormal"),
            ("Colors:Button", "ForegroundNormal", "BackgroundNormal"),
            ("Colors:Window", "ForegroundNormal", "BackgroundNormal"),
            ("Colors:Selection", "ForegroundNormal", "BackgroundNormal"),
            ("Colors:Tooltip", "ForegroundNormal", "BackgroundNormal"),
            (
                "Colors:Complementary",
                "ForegroundNormal",
                "BackgroundNormal",
            ),
            ("Colors:Header", "ForegroundNormal", "BackgroundNormal"),
        ];
        for (group, fg, bg) in pairs {
            let ratio = contrast(color_of(&text, group, fg), color_of(&text, group, bg));
            assert!(ratio >= 4.5, "{group} {fg} on {bg} is {ratio:.2}:1");
        }
        assert_eq!(
            color_of(&text, "Colors:Window", "BackgroundNormal"),
            (0, 0, 0)
        );
        assert_eq!(
            color_of(&text, "Colors:View", "BackgroundNormal"),
            (0, 0, 0)
        );
        assert_eq!(
            color_of(&text, "Colors:View", "DecorationFocus"),
            (0, 229, 255)
        );
        assert_eq!(
            color_of(&text, "Colors:View", "ForegroundNegative"),
            (255, 46, 136)
        );
        let decoration =
            fs::read_to_string(share.join("aurorae/themes/surfos-nightwave/decoration.svg"))
                .unwrap();
        assert!(decoration.contains("#00E5FF") || decoration.contains("#00e5ff"));
        assert!(decoration.contains("#FF2E88") || decoration.contains("#ff2e88"));
        true
    }

    #[test]
    fn wallpaper_replacement_is_single_line() {
        let uri = "file:///usr/share/wallpapers/SurfOSLumen/contents/images/1280x720.png";
        let next = set_wallpaper_line("Image=file:///tmp/old\n", uri);
        assert_eq!(next, format!("Image={uri}\n"));
        assert!(!uri.contains('\n'));
    }

    #[test]
    fn browser_style_marker_is_the_style_id() {
        assert_eq!(browser_style_marker("nightwave").unwrap(), "nightwave\n");
        assert!(browser_style_marker("../crest").is_err());
        assert!(browser_style_marker("luna").is_err());
    }
}
