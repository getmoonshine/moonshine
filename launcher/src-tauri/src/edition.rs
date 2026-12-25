//! Moonshine: the public version, which `make-installer.ps1` builds with `MOONSHINE_PUBLIC=1`. It has a version and a
//! settings folder of its own, no Engine page (the engine's rules are as they ship), and consoles held to 30.

pub(crate) const PUBLIC: bool = option_env!("MOONSHINE_PUBLIC").is_some();

pub(crate) const VERSION: &str =
    if PUBLIC { include_str!("../../../MOONSHINE_PUBLIC_VERSION") } else { include_str!("../../../MOONSHINE_VERSION") };

/// The switches in use: only Boost is the player's in the public version.
pub(crate) fn engine_off(launch: &crate::config::LaunchOptions, key: &str) -> bool {
    !PUBLIC && launch.engine_off.iter().any(|off| off == key)
}

pub(crate) fn engine_on(launch: &crate::config::LaunchOptions, key: &str) -> bool {
    (!PUBLIC || key == crate::boost::SWITCH) && launch.engine_on.iter().any(|on| on == key)
}

pub(crate) fn console(profile: &str) -> bool {
    matches!(profile, "Series S" | "Series X" | "PS5" | "PS5 Pro")
}
