// SPDX-License-Identifier: Apache-2.0
//! Helm stores a small set of desktop preferences.
//!
//! Anything under `security.*` is refused. Core protections have no off switch
//! in this process, including on a developer image.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use surfos_common::{is_locked_key, known_style};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HelmError {
    #[error("setting {0} is locked")]
    Locked(String),
    #[error("unknown setting {0}")]
    Unknown(String),
    #[error("invalid value for {0}")]
    Value(String),
    #[error("preferences file could not be read")]
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    #[serde(default = "default_style")]
    pub desktop_style: String,
    #[serde(default = "default_true")]
    pub clock_24h: bool,
    #[serde(default)]
    pub night_color: bool,
    #[serde(default = "default_volume")]
    pub volume_percent: u8,
    #[serde(default)]
    pub microphone: bool,
    #[serde(default)]
    pub camera: bool,
    #[serde(default)]
    pub bluetooth: bool,
}

fn default_style() -> String {
    "crest".to_string()
}
fn default_true() -> bool {
    true
}
fn default_volume() -> u8 {
    40
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            desktop_style: default_style(),
            clock_24h: true,
            night_color: false,
            volume_percent: 40,
            microphone: false,
            camera: false,
            bluetooth: false,
        }
    }
}

pub fn apply_change(prefs: &mut Preferences, key: &str, value: &str) -> Result<(), HelmError> {
    if is_locked_key(key) {
        return Err(HelmError::Locked(key.to_string()));
    }
    match key {
        "desktop.style" => {
            if !known_style(value) {
                return Err(HelmError::Value(key.to_string()));
            }
            prefs.desktop_style = value.to_string();
        }
        "desktop.clock_24h" => prefs.clock_24h = parse_bool(key, value)?,
        "desktop.night_color" => prefs.night_color = parse_bool(key, value)?,
        "sound.volume_percent" => {
            let parsed: u8 = value
                .parse()
                .map_err(|_| HelmError::Value(key.to_string()))?;
            if parsed > 100 {
                return Err(HelmError::Value(key.to_string()));
            }
            prefs.volume_percent = parsed;
        }
        "privacy.microphone" => prefs.microphone = parse_bool(key, value)?,
        "privacy.camera" => prefs.camera = parse_bool(key, value)?,
        "network.bluetooth" => prefs.bluetooth = parse_bool(key, value)?,
        _ => return Err(HelmError::Unknown(key.to_string())),
    }
    Ok(())
}

fn parse_bool(key: &str, value: &str) -> Result<bool, HelmError> {
    match value {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err(HelmError::Value(key.to_string())),
    }
}

pub fn to_toml(prefs: &Preferences) -> Result<String, HelmError> {
    toml::to_string_pretty(prefs).map_err(|_| HelmError::Io)
}

pub fn from_toml(text: &str) -> Result<Preferences, HelmError> {
    toml::from_str(text).map_err(|_| HelmError::Io)
}

pub fn locked_catalog() -> &'static [&'static str] {
    surfos_common::LOCKED_KEYS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_style_changes_and_security_does_not() {
        let mut prefs = Preferences::default();
        apply_change(&mut prefs, "desktop.style", "lumen").unwrap();
        assert_eq!(prefs.desktop_style, "lumen");
        apply_change(&mut prefs, "desktop.style", "nightwave").unwrap();
        assert_eq!(prefs.desktop_style, "nightwave");
        assert!(apply_change(&mut prefs, "security.firewall", "off").is_err());
        assert!(apply_change(&mut prefs, "security.selinux", "permissive").is_err());
        assert!(apply_change(&mut prefs, "security.developer_mode", "true").is_err());
        assert!(apply_change(&mut prefs, "security.telemetry", "true").is_err());
        assert_eq!(prefs.desktop_style, "nightwave");
    }

    #[test]
    fn volume_and_bools_are_bounded() {
        let mut prefs = Preferences::default();
        assert!(apply_change(&mut prefs, "sound.volume_percent", "101").is_err());
        apply_change(&mut prefs, "sound.volume_percent", "15").unwrap();
        assert_eq!(prefs.volume_percent, 15);
        apply_change(&mut prefs, "privacy.microphone", "on").unwrap();
        assert!(prefs.microphone);
        assert!(apply_change(&mut prefs, "desktop.style", "luna").is_err());
    }

    #[test]
    fn round_trip_toml() {
        let prefs = Preferences::default();
        let text = to_toml(&prefs).unwrap();
        let loaded = from_toml(&text).unwrap();
        assert_eq!(loaded, prefs);
    }
}
