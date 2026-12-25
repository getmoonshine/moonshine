mod casts;
mod curves;
mod mounts;
mod overlaps;
mod replays;
mod slots;
mod tags;
mod walk;

pub(super) fn install() {
    if !is_x86_feature_detected!("fma") {
        return;
    }
    casts::install();
    mounts::install();
    replays::install();
    slots::install();
    tags::install();
    walk::install();
}

/// Those compared with the game's own on random input, bit for bit ([`super::GROUPS`]).
pub(super) fn checked() {
    if is_x86_feature_detected!("fma") {
        curves::install();
        overlaps::install();
    }
}
