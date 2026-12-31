//! Safe, versioned user configuration for Ember (`bd-ember`).

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bd_pty::ShellProfile;
use bd_terminal_view::{BellMode, CursorShape, TerminalConfig, TerminalPalette};
use bd_theme::Theme;
use serde::{Deserialize, Serialize};

/// Current configuration schema version.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// Serializable cursor shape preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorStylePref {
    /// Filled block cursor.
    #[default]
    Block,
    /// Vertical bar cursor.
    Bar,
    /// Horizontal underline cursor.
    Underline,
}

impl CursorStylePref {
    /// Convert to `bd_terminal_view::CursorShape`.
    pub fn to_vt(self) -> CursorShape {
        match self {
            Self::Block => CursorShape::Block,
            Self::Bar => CursorShape::Bar,
            Self::Underline => CursorShape::Underline,
        }
    }
}

/// Serializable bell preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BellPref {
    /// Subtle visual border flash.
    #[default]
    Visual,
    /// Silent.
    Off,
}

impl BellPref {
    /// Convert to `bd_terminal_view::BellMode`.
    pub fn to_vt(self) -> BellMode {
        match self {
            Self::Visual => BellMode::Visual,
            Self::Off => BellMode::Off,
        }
    }
}

/// Serializable shell profile preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellProfilePref {
    /// User's configured `$SHELL` (or `/bin/sh`).
    #[default]
    Default,
    /// Fish shell.
    Fish,
    /// GNU Bash.
    Bash,
    /// Zsh.
    Zsh,
    /// Baby Dragon Weft shell (optional).
    Weft,
}

impl ShellProfilePref {
    /// Parse a CLI `--profile` name.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "default" => Some(Self::Default),
            "fish" => Some(Self::Fish),
            "bash" => Some(Self::Bash),
            "zsh" => Some(Self::Zsh),
            "weft" => Some(Self::Weft),
            _ => None,
        }
    }

    /// Convert to `bd_pty::ShellProfile`.
    pub fn to_pty(self) -> ShellProfile {
        match self {
            Self::Default => ShellProfile::Default,
            Self::Fish => ShellProfile::Fish,
            Self::Bash => ShellProfile::Bash,
            Self::Zsh => ShellProfile::Zsh,
            Self::Weft => ShellProfile::Weft,
        }
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "System Shell",
            Self::Fish => "fish",
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Weft => "Weft",
        }
    }
}

/// Persistent Ember configuration stored in `$XDG_CONFIG_HOME/baby-dragon/ember.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmberConfig {
    /// Schema version for forward-compatible migrations.
    pub schema_version: u32,
    /// Monospace font family.
    pub font_family: String,
    /// Font size in logical points.
    pub font_size: f32,
    /// Default cursor shape.
    pub cursor_shape: CursorStylePref,
    /// Whether the cursor blinks when focused.
    pub cursor_blink: bool,
    /// Optional theme override (`None` follows shared Baby Dragon theme).
    pub theme_override: Option<Theme>,
    /// Terminal background opacity (`0.5..=1.0`).
    pub background_opacity: f32,
    /// Scrollback history limit in lines.
    pub scrollback_lines: usize,
    /// Bell handling mode.
    pub bell: BellPref,
    /// Automatically scroll to bottom on keyboard input.
    pub scroll_on_input: bool,
    /// Automatically scroll to bottom on new output.
    pub scroll_on_output: bool,
    /// Preferred shell profile for new tabs/panes.
    pub shell_profile: ShellProfilePref,
    /// Ask for confirmation before closing a pane with a live foreground process.
    pub confirm_close_running: bool,
}

impl Default for EmberConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            font_family: "JetBrains Mono".to_string(),
            font_size: 13.5,
            cursor_shape: CursorStylePref::Block,
            cursor_blink: true,
            theme_override: None,
            background_opacity: 1.0,
            scrollback_lines: 10_000,
            bell: BellPref::Visual,
            scroll_on_input: true,
            scroll_on_output: false,
            shell_profile: ShellProfilePref::Default,
            confirm_close_running: true,
        }
    }
}

impl EmberConfig {
    /// Clamp numeric fields to safe bounds.
    pub fn sanitized(mut self) -> Self {
        self.schema_version = CONFIG_SCHEMA_VERSION;
        if self.font_family.trim().is_empty() {
            self.font_family = "JetBrains Mono".to_string();
        }
        self.font_size = if self.font_size.is_finite() {
            self.font_size.clamp(8.0, 40.0)
        } else {
            13.5
        };
        self.background_opacity = if self.background_opacity.is_finite() {
            self.background_opacity.clamp(0.5, 1.0)
        } else {
            1.0
        };
        self.scrollback_lines = self.scrollback_lines.clamp(500, 100_000);
        self
    }

    /// Resolve the active [`Theme`] (override or shared desktop theme).
    pub fn effective_theme(&self, shared: Theme) -> Theme {
        self.theme_override.unwrap_or(shared)
    }

    /// Build a [`TerminalConfig`] for spawning or updating a [`bd_terminal_view::TerminalView`].
    pub fn to_terminal_config(
        &self,
        shared_theme: Theme,
        shell_override: Option<ShellProfile>,
        cwd: Option<PathBuf>,
    ) -> TerminalConfig {
        let theme = self.effective_theme(shared_theme);
        TerminalConfig {
            shell: shell_override.unwrap_or_else(|| self.shell_profile.to_pty()),
            working_directory: cwd,
            font_family: self.font_family.clone(),
            font_size: self.font_size,
            cursor_shape: self.cursor_shape.to_vt(),
            cursor_blink: self.cursor_blink,
            scrollback_lines: self.scrollback_lines,
            scroll_on_input: self.scroll_on_input,
            scroll_on_output: self.scroll_on_output,
            background_opacity: self.background_opacity,
            bell: self.bell.to_vt(),
            palette: TerminalPalette::from_theme(theme),
            ..TerminalConfig::default()
        }
    }

    /// Default XDG config path (`$XDG_CONFIG_HOME/baby-dragon/ember.json`).
    pub fn default_path() -> Option<PathBuf> {
        let base = config_base(
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        )?;
        Some(base.join("baby-dragon").join("ember.json"))
    }

    /// Load configuration from `path`, falling back cleanly to defaults if missing or malformed.
    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Self>(&raw)
            .unwrap_or_default()
            .sanitized()
    }

    /// Atomically write configuration to `path`.
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let clean = self.clone().sanitized();
        let json = serde_json::to_string_pretty(&clean).map_err(io::Error::other)?;
        // An exclusively created sibling cannot follow a planted link or be
        // shared with another Ember window saving at the same moment.
        let (tmp, mut file) = create_unique_sibling(path)?;
        let written = file
            .write_all(json.as_bytes())
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&tmp, path));
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    }
}

fn create_unique_sibling(path: &Path) -> io::Result<(PathBuf, fs::File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..64 {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("json.{}.{serial}.tmp", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => return Ok((tmp, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

/// XDG base directories must be absolute; relative values are ignored.
fn config_base(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let absolute = |value: OsString| Some(PathBuf::from(value)).filter(|p| p.is_absolute());
    xdg.and_then(absolute)
        .or_else(|| home.and_then(absolute).map(|h| h.join(".config")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_sanitization() {
        let dir = tempfile::tempdir().ok();
        let Some(dir) = dir else {
            return;
        };
        let path = dir.path().join("ember.json");
        let cfg = EmberConfig {
            font_size: 16.0,
            cursor_shape: CursorStylePref::Bar,
            cursor_blink: false,
            theme_override: Some(Theme::Ember),
            background_opacity: 0.92,
            scrollback_lines: 25_000,
            shell_profile: ShellProfilePref::Fish,
            ..EmberConfig::default()
        };
        assert!(cfg.save_to(&path).is_ok());
        let loaded = EmberConfig::load_from(&path);
        assert_eq!(loaded, cfg);
        let left = fs::read_dir(dir.path()).map(Iterator::count).ok();
        assert_eq!(left, Some(1), "no temporary files remain");

        let crazy = EmberConfig {
            font_size: 999.0,
            background_opacity: -1.0,
            scrollback_lines: 1,
            font_family: "   ".to_string(),
            ..EmberConfig::default()
        }
        .sanitized();
        assert_eq!(crazy.font_size, 40.0);
        assert_eq!(crazy.background_opacity, 0.5);
        assert_eq!(crazy.scrollback_lines, 500);
        assert_eq!(crazy.font_family, "JetBrains Mono");
    }

    #[test]
    fn saving_never_writes_through_an_existing_temporary_link() {
        let Ok(dir) = tempfile::tempdir() else {
            return;
        };
        let victim = dir.path().join("victim");
        assert!(fs::write(&victim, "keep").is_ok());
        let planted = dir.path().join("ember.json.tmp");
        assert!(std::os::unix::fs::symlink(&victim, planted).is_ok());
        let path = dir.path().join("ember.json");
        assert!(EmberConfig::default().save_to(&path).is_ok());
        assert_eq!(fs::read_to_string(&victim).ok().as_deref(), Some("keep"));
    }

    #[test]
    fn relative_base_directories_are_ignored() {
        let os = |s: &str| Some(OsString::from(s));
        assert_eq!(config_base(os("/x"), os("/h")), Some("/x".into()));
        assert_eq!(config_base(os("x"), os("/h")), Some("/h/.config".into()));
        assert_eq!(config_base(os(""), os("h")), None);
    }
}
