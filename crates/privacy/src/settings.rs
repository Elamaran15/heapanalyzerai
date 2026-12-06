use crate::{PrivacyError, workspace};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub offline: bool,
    pub purge_days: u32,
    pub mask_all: bool,
    /// Packages that are "your code", set by the user; empty means automatic (sources, else a guess).
    pub app_packages: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            offline: true,
            purge_days: 30,
            mask_all: false,
            app_packages: Vec::new(),
        }
    }
}

/// Trims, drops empty entries and repeats, and refuses anything that is not a Java package name.
pub fn clean_packages(raw: &[String]) -> Result<Vec<String>, String> {
    let ident = |s: &str| {
        let mut c = s.chars();
        c.next()
            .is_some_and(|f| f.is_ascii_alphabetic() || f == '_' || f == '$')
            && c.all(|x| x.is_ascii_alphanumeric() || x == '_' || x == '$')
    };
    let mut out: Vec<String> = Vec::new();
    for p in raw.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        if !p.split('.').all(ident) {
            return Err(format!(
                "\"{p}\" is not a Java package name, for example com.acme.shop."
            ));
        }
        if !out.iter().any(|o| o == p) {
            out.push(p.to_owned());
        }
    }
    Ok(out)
}

/// Missing file is the defaults; a corrupt one is an error, never silently replaced.
pub fn load(root: &Path) -> Result<Settings, PrivacyError> {
    match std::fs::read(root.join("settings.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| PrivacyError::Settings(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(PrivacyError::Settings(e.to_string())),
    }
}

pub fn save(root: &Path, s: &Settings) -> Result<(), PrivacyError> {
    std::fs::create_dir_all(root)?;
    let tmp = root.join("settings.json.tmp");
    let json = serde_json::to_vec_pretty(s).map_err(|e| PrivacyError::Settings(e.to_string()))?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, root.join("settings.json"))?;
    Ok(())
}

/// Fail closed: any load error keeps the network blocked.
fn allowed(r: &Result<Settings, PrivacyError>) -> bool {
    r.as_ref().map(|s| !s.offline).unwrap_or(false)
}

pub fn net_allowed() -> bool {
    allowed(&load(&workspace::root()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("privacy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn settings_default_is_offline() {
        let d = tmp("settings_default");
        assert_eq!(
            load(&d).unwrap(),
            Settings {
                offline: true,
                purge_days: 30,
                mask_all: false,
                app_packages: vec![],
            }
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn settings_round_trip() {
        let d = tmp("settings_rt");
        let s = Settings {
            offline: false,
            purge_days: 7,
            mask_all: true,
            app_packages: vec!["com.acme".into()],
        };
        save(&d, &s).unwrap();
        assert_eq!(load(&d).unwrap(), s);
        save(&d, &Settings::default()).unwrap();
        assert_eq!(load(&d).unwrap(), Settings::default());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn corrupt_settings_is_an_error_and_net_stays_blocked() {
        let d = tmp("settings_corrupt");
        std::fs::write(d.join("settings.json"), "{not json").unwrap();
        let r = load(&d);
        assert!(matches!(r, Err(PrivacyError::Settings(_))));
        assert!(!allowed(&r));
        let online = Settings {
            offline: false,
            ..Settings::default()
        };
        assert!(allowed(&Ok(online)));
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[cfg(test)]
mod app_package_tests {
    use super::*;

    #[test]
    fn old_settings_without_app_packages_load() {
        let s: Settings =
            serde_json::from_str(r#"{"offline":false,"purge_days":7,"mask_all":true}"#).unwrap();
        assert!(s.app_packages.is_empty() && !s.offline);
    }

    #[test]
    fn clean_packages_trims_and_drops_empties() {
        let raw = [
            " com.acme ".to_string(),
            String::new(),
            "com.acme".into(),
            "org.acme_2.$x".into(),
        ];
        assert_eq!(clean_packages(&raw).unwrap(), ["com.acme", "org.acme_2.$x"]);
    }

    #[test]
    fn clean_packages_refuses_invalid_text() {
        for bad in ["com..x", "1abc", "a b", "com.acme.", ".com"] {
            let e = clean_packages(&[bad.to_string()]).unwrap_err();
            assert!(e.contains(bad.trim()), "{e}");
        }
    }
}
