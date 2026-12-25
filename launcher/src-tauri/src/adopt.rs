//! Moonshine's first start beside an installed VODKA: its launcher settings
//! are copied over, so the game folder, saves, settings.ini and shader cache
//! are the ones already in use. VODKA's own file is only read. A copy in an
//! `import` folder beside the launcher goes before the installed one's.
use std::path::Path;

use anyhow::Result;
use tauri::{AppHandle, Manager};

use crate::config::{Config, Theme};

const VODKA: &str = "app.skuza.vodka";

pub fn from_vodka(app: &AppHandle, base: &Path) -> Result<()> {
    let old = app.path().app_config_dir()?.with_file_name(VODKA);
    let exe = std::env::current_exe()?;
    let core = exe.with_file_name("moonshine-core.exe");
    let import = exe.with_file_name("import");
    copy(if import.join("launcher-config.json").is_file() { &import } else { &old }, base, &core)
}

fn copy(old: &Path, base: &Path, core: &Path) -> Result<()> {
    if base.join("launcher-config.json").exists() {
        return Ok(());
    }
    let Some(mut config) = Config::read_saved(old)? else { return Ok(()) };
    if config.paths.data_dir.as_os_str().is_empty() {
        config.paths.data_dir = old.join("data");
    }
    if config.paths.cache_dir.as_os_str().is_empty() {
        config.paths.cache_dir = old.join("cache");
    }
    if core.is_file() {
        config.paths.larp_exe = core.to_owned();
    }
    config.theme = Theme::default();
    std::fs::create_dir_all(base)?;
    config.save(base)
}

#[test]
fn settings_come_over_once_and_the_old_file_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new, core) = (dir.path().join("old"), dir.path().join("new"), dir.path().join("moonshine-core.exe"));
    std::fs::create_dir(&old).unwrap();
    std::fs::write(&core, b"MZ").unwrap();
    copy(&old, &new, &core).unwrap();
    assert!(!new.exists());
    let text = r#"{"activeProfile":"Mine","launch":{"perfOverlay":true},"theme":{"preset":"vice","colors":{}}}"#;
    std::fs::write(old.join("launcher-config.json"), text).unwrap();
    copy(&old, &new, &core).unwrap();
    let config = Config::read_saved(&new).unwrap().unwrap();
    assert_eq!(config.paths.larp_exe, core);
    assert_eq!(config.paths.data_dir, old.join("data"));
    assert_eq!(config.paths.cache_dir, old.join("cache"));
    assert_eq!((config.active_profile.as_str(), config.theme.preset.as_str()), ("Mine", "ember"));
    assert!(config.launch.perf_overlay);
    assert_eq!(std::fs::read_to_string(old.join("launcher-config.json")).unwrap(), text);
    std::fs::write(new.join("launcher-config.json"), b"kept").unwrap();
    copy(&old, &new, &core).unwrap();
    assert_eq!(std::fs::read(new.join("launcher-config.json")).unwrap(), b"kept");
}
