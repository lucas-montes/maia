//! Colors the user chose, and what the system asks for.
//!
//! The choice is a file of its own, `$XDG_CONFIG_HOME/maia/appearance.json`, so
//! Nix can write it while the secrets beside it (`config.json`) stay out of the
//! store. The system's light/dark, contrast and reduced motion come from the
//! XDG desktop portal (`org.freedesktop.appearance`).

use std::{
    collections::{BTreeMap, HashMap},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{mpsc, Mutex},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Runtime};
use zbus::zvariant::OwnedValue;

use crate::CommandResult;

/// What the file holds. Palette ids and colors are checked by the frontend,
/// which knows the palettes; one it does not know falls back to the default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Appearance {
    mode: Mode,
    dark: String,
    light: String,
    /// `base00` to `base0F`, as hex; a missing one keeps its default.
    custom_dark: BTreeMap<String, String>,
    custom_light: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    System,
    Dark,
    Light,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: Mode::System,
            dark: "custom".into(),
            light: "alucard".into(),
            custom_dark: BTreeMap::new(),
            custom_light: BTreeMap::new(),
        }
    }
}

/// The portal's settings; the default is "no preference" for each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct System {
    color_scheme: Option<Scheme>,
    high_contrast: bool,
    reduced_motion: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Scheme {
    Dark,
    Light,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppearanceData {
    appearance: Appearance,
    system: System,
    path: PathBuf,
    /// The file is a link or not writable: Nix or the user manages it.
    read_only: bool,
    /// Why the file could not be read; `appearance` is then the default.
    error: Option<String>,
}

// ---- The file ----

fn file_path() -> PathBuf {
    maia_read::config::user_config_dir().join("appearance.json")
}

fn load(path: &Path) -> Result<Appearance, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Appearance::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Saving renames a new file into place, which would replace a link with a
/// plain file and detach it from what manages it.
fn is_managed(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink() || m.permissions().readonly())
}

fn save(path: &Path, appearance: &Appearance) -> Result<(), String> {
    if is_managed(path) {
        return Err(format!(
            "{} is managed outside Maia, so it was not changed",
            path.display()
        ));
    }
    // A file with a typo in it is still the user's; do not write over it.
    load(path)?;
    let write = || -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, serde_json::to_vec_pretty(appearance)?)?;
        std::fs::rename(&temp, path)
    };
    write().map_err(|e| format!("writing {}: {e}", path.display()))
}

// ---- The system ----

const NAMESPACE: &str = "org.freedesktop.appearance";

/// The last settings the portal gave, kept current by [`watch`].
static SYSTEM: Mutex<Option<System>> = Mutex::new(None);

fn system() -> System {
    SYSTEM
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .unwrap_or_default()
}

impl System {
    /// Takes one portal setting. Unknown keys and values mean no preference.
    fn set(&mut self, key: &str, value: u32) {
        match key {
            "color-scheme" => {
                self.color_scheme = match value {
                    1 => Some(Scheme::Dark),
                    2 => Some(Scheme::Light),
                    _ => None,
                }
            }
            "contrast" => self.high_contrast = value == 1,
            "reduced-motion" => self.reduced_motion = value == 1,
            _ => {}
        }
    }
}

/// Reads the portal, then calls `changed` with every change until the bus goes
/// away. Returns at once when there is no portal.
fn watch(changed: impl Fn(System)) -> zbus::Result<()> {
    let bus = zbus::blocking::Connection::session()?;
    let portal = zbus::blocking::Proxy::new(
        &bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    // Subscribed before the first read, so no change falls between the two.
    let signals = portal.receive_signal("SettingChanged")?;

    let mut system = System::default();
    let all: HashMap<String, HashMap<String, OwnedValue>> =
        portal.call("ReadAll", &(vec![NAMESPACE],))?;
    for (key, value) in all.get(NAMESPACE).into_iter().flatten() {
        if let Ok(value) = u32::try_from(value) {
            system.set(key, value);
        }
    }
    changed(system);

    for signal in signals {
        let body = signal.body();
        let Ok((namespace, key, value)) = body.deserialize::<(String, String, OwnedValue)>() else {
            continue;
        };
        let before = system;
        if namespace == NAMESPACE {
            if let Ok(value) = u32::try_from(&value) {
                system.set(&key, value);
            }
        }
        if system != before {
            changed(system);
        }
    }
    Ok(())
}

// ---- The app ----

fn current() -> AppearanceData {
    let path = file_path();
    let (appearance, error) = match load(&path) {
        Ok(appearance) => (appearance, None),
        Err(e) => (Appearance::default(), Some(e)),
    };
    AppearanceData {
        appearance,
        system: system(),
        read_only: is_managed(&path),
        error,
        path,
    }
}

/// Gives the page its colors before its first paint, and an
/// `appearance-system` event whenever the system's settings change.
pub(crate) fn plugin<R: Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let (handle_tx, handle_rx) = mpsc::channel::<tauri::AppHandle<R>>();
    let (first_tx, first_rx) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let app = std::cell::OnceCell::new();
        let result = watch(|system| {
            let first = SYSTEM
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(system)
                .is_none();
            if first {
                let _ = first_tx.send(());
            }
            if app.get().is_none() {
                if let Ok(handle) = handle_rx.recv() {
                    let _ = app.set(handle);
                }
            }
            if let Some(app) = app.get() {
                let _ = app.emit("appearance-system", system);
            }
        });
        if let Err(e) = result {
            eprintln!("appearance: no desktop portal, so light or dark is not followed: {e}");
        }
    });
    // A portal that has to be started can take seconds; the window does not
    // wait for it, and the event corrects the colors when it answers.
    let _ = first_rx.recv_timeout(Duration::from_millis(300));

    let data = serde_json::to_string(&current()).expect("appearance is plain data");
    tauri::plugin::Builder::new("appearance")
        .js_init_script(format!("window.__MAIA_APPEARANCE__ = {data};"))
        .setup(move |app, _| {
            let _ = handle_tx.send(app.clone());
            Ok(())
        })
        .build()
}

#[tauri::command]
pub(crate) fn read_appearance() -> CommandResult<AppearanceData> {
    CommandResult {
        success: true,
        data: Some(current()),
        error: None,
    }
}

#[tauri::command]
pub(crate) fn save_appearance(appearance: Appearance) -> CommandResult<AppearanceData> {
    match save(&file_path(), &appearance) {
        Ok(()) => read_appearance(),
        Err(e) => CommandResult {
            success: false,
            data: None,
            error: Some(e),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder, removed when the test ends (also when it fails).
    fn dir(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("maia-appearance-{name}-"))
            .tempdir()
            .unwrap()
    }

    #[test]
    fn a_missing_file_is_the_default_and_saving_creates_it() {
        let scratch = dir("new");
        let path = scratch.path().join("maia/appearance.json");
        assert_eq!(load(&path).unwrap(), Appearance::default());

        let mut chosen = Appearance {
            mode: Mode::Light,
            light: "latte".into(),
            ..Default::default()
        };
        chosen.custom_dark.insert("base00".into(), "101010".into());
        save(&path, &chosen).unwrap();
        assert_eq!(load(&path).unwrap(), chosen);
        assert!(!is_managed(&path));
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let scratch = dir("partial");
        let path = scratch.path().join("appearance.json");
        std::fs::write(&path, r#"{ "dark": "nord" }"#).unwrap();
        assert_eq!(
            load(&path).unwrap(),
            Appearance {
                dark: "nord".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn a_broken_file_is_reported_and_kept() {
        let scratch = dir("broken");
        let path = scratch.path().join("appearance.json");
        std::fs::write(&path, "{ dark: nord }").unwrap();
        assert!(load(&path).unwrap_err().contains("appearance.json"));
        assert!(save(&path, &Appearance::default()).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ dark: nord }");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_or_read_only_file_is_never_replaced() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = dir("managed");
        let dir = scratch.path();
        let store = dir.join("store.json");
        std::fs::write(&store, r#"{ "dark": "nord" }"#).unwrap();
        let link = dir.join("appearance.json");
        std::os::unix::fs::symlink(&store, &link).unwrap();

        assert_eq!(load(&link).unwrap().dark, "nord");
        assert!(save(&link, &Appearance::default()).is_err());
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());

        std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o444)).unwrap();
        assert!(save(&store, &Appearance::default()).is_err());
        assert_eq!(load(&store).unwrap().dark, "nord");
    }

    #[test]
    fn portal_values_follow_the_spec() {
        let mut s = System::default();
        s.set("color-scheme", 2);
        s.set("contrast", 1);
        s.set("reduced-motion", 1);
        s.set("something-new", 1);
        assert_eq!(
            s,
            System {
                color_scheme: Some(Scheme::Light),
                high_contrast: true,
                reduced_motion: true
            }
        );
        s.set("color-scheme", 7);
        s.set("contrast", 7);
        assert_eq!((s.color_scheme, s.high_contrast), (None, false));
    }
}
