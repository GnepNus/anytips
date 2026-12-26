use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::menu::MenuItem;
use tauri::{AppHandle, Wry};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

pub const DEFAULT_QUICK_SEARCH: &str = "Ctrl+Alt+Space";
pub const DEFAULT_QUICK_CAPTURE: &str = "Ctrl+Alt+N";
const SETTINGS_FILE: &str = "settings.json";

fn modifier_mask() -> Modifiers {
    Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::SUPER
}

/// User-configurable global shortcuts. Stored as canonical accelerator strings
/// such as `Ctrl+Alt+Space`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutSettings {
    pub quick_search: String,
    pub quick_capture: String,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        Self {
            quick_search: DEFAULT_QUICK_SEARCH.to_string(),
            quick_capture: DEFAULT_QUICK_CAPTURE.to_string(),
        }
    }
}

/// Result of reading or changing the shortcut bindings. `*Active` reports
/// whether the operating system actually accepted the registration; a
/// shortcut can be configured yet inactive when another program owns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutStatus {
    pub quick_search: String,
    pub quick_capture: String,
    pub quick_search_active: bool,
    pub quick_capture_active: bool,
}

impl ShortcutStatus {
    fn inactive(settings: &ShortcutSettings) -> Self {
        Self {
            quick_search: settings.quick_search.clone(),
            quick_capture: settings.quick_capture.clone(),
            quick_search_active: false,
            quick_capture_active: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickAction {
    Search,
    Capture,
}

/// Parses a user supplied accelerator and enforces the app's safety rule:
/// a global shortcut must include at least one modifier so it cannot swallow
/// a plain key in every application.
pub fn parse_accelerator(input: &str) -> Result<Shortcut, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("快捷键不能为空".to_string());
    }
    let parsed = Shortcut::from_str(trimmed)
        .map_err(|_| format!("无法识别的快捷键组合：{trimmed}"))?;
    let mods = parsed.mods & modifier_mask();
    if mods.is_empty() {
        return Err(format!(
            "快捷键 {trimmed} 至少需要一个修饰键（Ctrl、Alt、Shift 或 Win）"
        ));
    }
    Ok(Shortcut::new(Some(mods), parsed.key))
}

fn key_label(code: Code) -> String {
    let debug = format!("{code:?}");
    if let Some(letter) = debug.strip_prefix("Key") {
        if letter.len() == 1 {
            return letter.to_string();
        }
    }
    if let Some(digit) = debug.strip_prefix("Digit") {
        if digit.len() == 1 {
            return digit.to_string();
        }
    }
    debug
}

/// Formats a parsed shortcut in the app's canonical display form:
/// `Ctrl`, then `Alt`, then `Shift`, then `Super`/Win, then the key.
pub fn canonical_accelerator(shortcut: &Shortcut) -> String {
    let mods = shortcut.mods & modifier_mask();
    let mut parts: Vec<String> = Vec::new();
    if mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl".to_string());
    }
    if mods.contains(Modifiers::ALT) {
        parts.push("Alt".to_string());
    }
    if mods.contains(Modifiers::SHIFT) {
        parts.push("Shift".to_string());
    }
    if mods.contains(Modifiers::SUPER) {
        parts.push("Super".to_string());
    }
    parts.push(key_label(shortcut.key));
    parts.join("+")
}

/// Validates a requested pair and returns the canonical strings to persist.
pub fn validate_pair(quick_search: &str, quick_capture: &str) -> Result<ShortcutSettings, String> {
    let search = parse_accelerator(quick_search)?;
    let capture = parse_accelerator(quick_capture)?;
    if search == capture {
        return Err("快速搜索和快速记录不能使用相同的快捷键".to_string());
    }
    Ok(ShortcutSettings {
        quick_search: canonical_accelerator(&search),
        quick_capture: canonical_accelerator(&capture),
    })
}

/// Repairs values read from disk: anything unparsable or duplicated falls
/// back to the defaults instead of leaving the app without working hotkeys.
pub fn sanitize_settings(candidate: ShortcutSettings) -> ShortcutSettings {
    let default_search = parse_accelerator(DEFAULT_QUICK_SEARCH).expect("default shortcut parses");
    let default_capture = parse_accelerator(DEFAULT_QUICK_CAPTURE).expect("default shortcut parses");
    let mut search = parse_accelerator(&candidate.quick_search).unwrap_or(default_search);
    let mut capture = parse_accelerator(&candidate.quick_capture).unwrap_or(default_capture);
    if search == capture {
        search = default_search;
        capture = default_capture;
    }
    ShortcutSettings {
        quick_search: canonical_accelerator(&search),
        quick_capture: canonical_accelerator(&capture),
    }
}

pub fn settings_path(root: &Path) -> PathBuf {
    root.join(SETTINGS_FILE)
}

pub fn load_shortcut_settings(root: &Path) -> ShortcutSettings {
    let fallback = ShortcutSettings::default();
    let Ok(bytes) = fs::read(settings_path(root)) else {
        return fallback;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return fallback;
    };
    let Some(section) = value.get("shortcuts") else {
        return fallback;
    };
    let candidate = ShortcutSettings {
        quick_search: section
            .get("quickSearch")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        quick_capture: section
            .get("quickCapture")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
    };
    sanitize_settings(candidate)
}

/// Persists the shortcut section while keeping any other keys in the
/// settings file intact.
pub fn save_shortcut_settings(root: &Path, settings: &ShortcutSettings) -> Result<(), String> {
    let path = settings_path(root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("无法创建设置目录：{error}"))?;
    }
    let mut document = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(|value| value.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    document["shortcuts"] = serde_json::json!({
        "quickSearch": settings.quick_search,
        "quickCapture": settings.quick_capture,
    });
    let json = serde_json::to_vec_pretty(&document)
        .map_err(|error| format!("无法序列化设置：{error}"))?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, json).map_err(|error| format!("无法写入设置：{error}"))?;
    fs::rename(&temp, &path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("无法保存设置：{error}")
    })
}

struct TrayShortcutItems {
    search: MenuItem<Wry>,
    capture: MenuItem<Wry>,
}

struct BindingsInner {
    settings: ShortcutSettings,
    shortcuts: (Shortcut, Shortcut),
    search_active: bool,
    capture_active: bool,
    tray: Option<TrayShortcutItems>,
}

impl BindingsInner {
    fn status(&self) -> ShortcutStatus {
        ShortcutStatus {
            quick_search: self.settings.quick_search.clone(),
            quick_capture: self.settings.quick_capture.clone(),
            quick_search_active: self.search_active,
            quick_capture_active: self.capture_active,
        }
    }
}

/// Owns the configured global shortcuts, their OS registration state and the
/// tray menu labels that advertise them.
pub struct ShortcutBindings {
    root: PathBuf,
    inner: Mutex<BindingsInner>,
}

impl ShortcutBindings {
    pub fn new(root: PathBuf) -> Self {
        let settings = load_shortcut_settings(&root);
        let search = parse_accelerator(&settings.quick_search)
            .expect("sanitized quick search shortcut parses");
        let capture = parse_accelerator(&settings.quick_capture)
            .expect("sanitized quick capture shortcut parses");
        Self {
            root,
            inner: Mutex::new(BindingsInner {
                settings,
                shortcuts: (search, capture),
                search_active: false,
                capture_active: false,
                tray: None,
            }),
        }
    }

    pub fn set_tray_items(&self, search: MenuItem<Wry>, capture: MenuItem<Wry>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.tray = Some(TrayShortcutItems { search, capture });
        }
    }

    pub fn status(&self) -> ShortcutStatus {
        match self.inner.lock() {
            Ok(inner) => inner.status(),
            Err(_) => ShortcutStatus::inactive(&ShortcutSettings::default()),
        }
    }

    /// Registers the persisted shortcuts at startup. A shortcut that cannot be
    /// registered (usually owned by another program) stays configured but is
    /// reported as inactive so the user can rebind it in settings.
    pub fn register_configured(&self, app: &AppHandle) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let manager = app.global_shortcut();
        let (search, capture) = inner.shortcuts;
        let search_active = match manager.register(search) {
            Ok(()) => true,
            Err(error) => {
                eprintln!(
                    "无法注册全局快捷键 {}：{error}",
                    inner.settings.quick_search
                );
                false
            }
        };
        let capture_active = match manager.register(capture) {
            Ok(()) => true,
            Err(error) => {
                eprintln!(
                    "无法注册全局快捷键 {}：{error}",
                    inner.settings.quick_capture
                );
                false
            }
        };
        inner.search_active = search_active;
        inner.capture_active = capture_active;
    }

    pub fn action_for(&self, shortcut: &Shortcut) -> Option<QuickAction> {
        let inner = self.inner.lock().ok()?;
        let id = shortcut.id();
        if inner.search_active && inner.shortcuts.0.id() == id {
            Some(QuickAction::Search)
        } else if inner.capture_active && inner.shortcuts.1.id() == id {
            Some(QuickAction::Capture)
        } else {
            None
        }
    }

    /// Validates, registers and persists a new shortcut pair. Registration is
    /// transactional: if any new shortcut is rejected by the OS, previously
    /// working bindings stay registered and the settings file is untouched.
    pub fn apply(&self, app: &AppHandle, quick_search: &str, quick_capture: &str) -> Result<ShortcutStatus, String> {
        let next = validate_pair(quick_search, quick_capture)?;
        let search = parse_accelerator(&next.quick_search)?;
        let capture = parse_accelerator(&next.quick_capture)?;

        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "快捷键状态锁不可用".to_string())?;
        let manager = app.global_shortcut();
        let old = inner.shortcuts;
        let old_active = (inner.search_active, inner.capture_active);

        let targets = [
            (search, "快速搜索"),
            (capture, "快速记录"),
        ];
        let mut newly_registered: Vec<Shortcut> = Vec::new();
        for (shortcut, purpose) in targets {
            let already_ours = (old.0 == shortcut && old_active.0)
                || (old.1 == shortcut && old_active.1);
            if already_ours || manager.is_registered(shortcut) {
                continue;
            }
            if manager.register(shortcut).is_err() {
                for added in &newly_registered {
                    let _ = manager.unregister(*added);
                }
                return Err(format!(
                    "{purpose}快捷键 {} 无法注册，可能已被其他程序占用",
                    canonical_accelerator(&shortcut)
                ));
            }
            newly_registered.push(shortcut);
        }

        // Release bindings that are no longer part of the new pair.
        let keeps = |shortcut: Shortcut| shortcut == search || shortcut == capture;
        let released: Vec<Shortcut> = [(old.0, old_active.0), (old.1, old_active.1)]
            .into_iter()
            .filter(|(shortcut, active)| *active && !keeps(*shortcut))
            .map(|(shortcut, _)| shortcut)
            .collect();
        for shortcut in &released {
            let _ = manager.unregister(*shortcut);
        }

        if let Err(error) = save_shortcut_settings(&self.root, &next) {
            // Undo the registration changes so runtime state keeps matching disk.
            for added in &newly_registered {
                let _ = manager.unregister(*added);
            }
            for shortcut in &released {
                let _ = manager.register(*shortcut);
            }
            return Err(error);
        }

        inner.settings = next.clone();
        inner.shortcuts = (search, capture);
        inner.search_active = true;
        inner.capture_active = true;

        let (search_text, capture_text) = (
            format!("快捷查找  {}", next.quick_search),
            format!("快速记录  {}", next.quick_capture),
        );
        if let Some(tray) = inner.tray.as_ref() {
            let _ = tray.search.set_text(&search_text);
            let _ = tray.capture.set_text(&capture_text);
        }
        Ok(inner.status())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn missing_settings_file_uses_defaults() {
        let dir = tempdir().unwrap();
        assert_eq!(load_shortcut_settings(dir.path()), ShortcutSettings::default());
    }

    #[test]
    fn saved_shortcuts_round_trip_in_canonical_form() {
        let dir = tempdir().unwrap();
        let validated = validate_pair("ctrl + shift + k", "Alt+F5").unwrap();
        assert_eq!(validated.quick_search, "Ctrl+Shift+K");
        assert_eq!(validated.quick_capture, "Alt+F5");
        save_shortcut_settings(dir.path(), &validated).unwrap();
        assert_eq!(load_shortcut_settings(dir.path()), validated);
    }

    #[test]
    fn saving_shortcuts_keeps_unrelated_settings_keys() {
        let dir = tempdir().unwrap();
        fs::write(
            settings_path(dir.path()),
            r#"{"theme":"dark","shortcuts":{"quickSearch":"Ctrl+Shift+K","quickCapture":"Alt+F5"}}"#,
        )
        .unwrap();
        let next = validate_pair("Ctrl+Alt+J", "Ctrl+Alt+M").unwrap();
        save_shortcut_settings(dir.path(), &next).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(settings_path(dir.path())).unwrap()).unwrap();
        assert_eq!(saved["theme"], "dark");
        assert_eq!(saved["shortcuts"]["quickSearch"], "Ctrl+Alt+J");
        assert_eq!(load_shortcut_settings(dir.path()), next);
    }

    #[test]
    fn corrupt_or_modifierless_saved_values_fall_back_to_defaults() {
        let dir = tempdir().unwrap();
        fs::write(
            settings_path(dir.path()),
            r#"{"shortcuts":{"quickSearch":"N","quickCapture":"not a shortcut"}}"#,
        )
        .unwrap();
        assert_eq!(load_shortcut_settings(dir.path()), ShortcutSettings::default());

        fs::write(settings_path(dir.path()), "not json at all").unwrap();
        assert_eq!(load_shortcut_settings(dir.path()), ShortcutSettings::default());
    }

    #[test]
    fn duplicate_saved_shortcuts_reset_to_defaults() {
        let dir = tempdir().unwrap();
        fs::write(
            settings_path(dir.path()),
            r#"{"shortcuts":{"quickSearch":"Ctrl+Shift+K","quickCapture":"Ctrl+Shift+K"}}"#,
        )
        .unwrap();
        assert_eq!(load_shortcut_settings(dir.path()), ShortcutSettings::default());
    }

    #[test]
    fn invalid_requested_pairs_are_rejected() {
        assert!(validate_pair("", "Ctrl+Alt+N").is_err());
        assert!(validate_pair("Ctrl+Alt+Space", "").is_err());
        assert!(validate_pair("N", "Ctrl+Alt+N").unwrap_err().contains("修饰键"));
        assert!(validate_pair("Ctrl+Alt", "Ctrl+Alt+N").is_err());
        assert!(validate_pair("Ctrl+Alt+Nonsense", "Ctrl+Alt+N").is_err());
        assert!(validate_pair("Ctrl+Alt+Space", "ctrl+alt+Space").unwrap_err().contains("相同"));
    }

    #[test]
    fn canonical_form_parses_back_to_the_same_shortcut() {
        for accelerator in [
            "Ctrl+Alt+Space",
            "Ctrl+Alt+N",
            "Ctrl+Shift+KeyK",
            "Alt+F5",
            "Ctrl+Alt+Shift+Digit1",
            "Super+KeyA",
            "Ctrl+Alt+ArrowUp",
            "Shift+Control+Alt+Super+Backquote",
        ] {
            let parsed = parse_accelerator(accelerator).unwrap_or_else(|error| panic!("{accelerator}: {error}"));
            let canonical = canonical_accelerator(&parsed);
            let reparsed = parse_accelerator(&canonical)
                .unwrap_or_else(|error| panic!("{canonical}: {error}"));
            assert_eq!(reparsed, parsed, "round trip failed for {accelerator}");
        }
    }
}
