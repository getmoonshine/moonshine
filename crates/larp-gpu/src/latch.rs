//! Moonshine: a rule that has cost a run its device is off in the next.
//!
//! Two rules ask the card's driver for something it is not known to do well
//! (`crate::shelf`; compacting prebuilt ray-tracing structures on RTX 50).
//! When the device is lost with one on, a file beside the pipeline cache
//! says so, and the rule stays off until the file is deleted.

use std::path::PathBuf;

pub(crate) const RT_COMPACT: &str = "rt-compact";
/// (By this name since 4.56, so that what went wrong with an older build does not keep it off.)
pub(crate) const SHELF: &str = "geometry-in-ram-2";

fn file(rule: &str) -> Option<PathBuf> {
    let dir = crate::pipeline::blobs::dir()?;
    Some(dir.with_file_name(format!("moonshine-{rule}.off")))
}

/// Whether `rule` may run: nothing says a run ended with it. Without a
/// folder to remember it in, it may not.
pub(crate) fn open(rule: &str) -> bool {
    let Some(file) = file(rule) else { return false };
    if !file.exists() {
        return true;
    }
    tracing::warn!(rule, file = %file.display(), "Moonshine: off since the graphics device was lost with it on; delete the file to try it again");
    false
}

pub(crate) fn trip(rule: &str) {
    if let Some(file) = file(rule) {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, b"The graphics device was lost with this rule on. Delete this file to try it again.\r\n");
    }
}

pub(crate) fn reset(rule: &str) {
    if let Some(file) = file(rule) {
        let _ = std::fs::remove_file(file);
    }
}

/// The device is gone: the rules in use are off from the next start on.
pub(crate) fn device_lost() {
    if crate::vendor::policy().compact_prebuilt_rt && crate::vendor::blackwell_gpu() {
        trip(RT_COMPACT);
    }
    if crate::shelf::used() {
        trip(SHELF);
    }
}
