//! Moonshine: how much of the card Windows keeps back from one program, on cards of 8 GB.
//!
//! Two values of Windows' graphics memory manager, undocumented, hold back a share of the card each. With 5 and 3 (percent)
//! they are what Hoptimode calls "Balanced". On an RTX 5060 the limit went from 7,127 to 7,263 MB with that or "Aggressive"
//! (3 and 2). It was these: of the 7,895 MB Windows counts, less 8 percent is 7,263, and its own 10 and 5, no more than 512
//! and 256 MB, leave 7,127. Reviewed and undone
//! like the pagefile: a preview, one Windows prompt, a restore point first, and a look at the result after. A restart
//! brings it in.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::pagefile::{BackupState, HelperCode, same_boot};
use super::{Check, Status};

/// `VideoMemoryFragmentationBuffer` and `ProcessBudgetCapBuffer`, in percent; `None`: not there, Windows' own.
pub(crate) type Values = [Option<u32>; 2];
pub(crate) const TARGET: [u32; 2] = [5, 3];
const TITLE: &str = "VRAM limit";
const ACCESS_DENIED: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Backup {
    pub(crate) before: Values,
    pub(crate) operation: String,
    pub(crate) state: BackupState,
    pub(crate) boot: u64,
}

impl Backup {
    /// Our change is still what is there.
    pub(crate) fn restorable(&self, now: &Result<Values, u32>) -> bool {
        self.state != BackupState::Restored && *now == Ok(TARGET.map(Some))
    }
}

/// The elevated helper's registry.
pub(crate) trait Store {
    fn read(&mut self) -> Result<Values, u32>;
    fn write(&mut self, index: usize, value: Option<u32>) -> Result<(), u32>;
    fn load_backup(&mut self) -> Result<Option<Backup>, u32>;
    fn save_backup(&mut self, backup: &Backup) -> Result<(), u32>;
}

/// Cards sold as 8 GB, by what Windows counts of them.
fn eight(vram_gb: f64) -> bool {
    (7.0..8.6).contains(&vram_gb)
}

/// Whether both values there leave as much as ours, or more.
fn raised(now: Values) -> bool {
    now.iter().zip(TARGET).all(|(now, target)| now.is_some_and(|v| v <= target))
}

/// Somebody else's value lower than ours is left alone: ours would take room away.
pub(crate) fn wanted(now: Values) -> bool {
    !raised(now) && now.iter().zip(TARGET).all(|(now, target)| now.is_none_or(|v| v >= target))
}

pub(crate) fn fingerprint(verb: &str, before: Values) -> String {
    let mut digest = Sha256::new();
    digest.update(format!("moonshine-vram-{verb}-v1 {before:?} {TARGET:?}"));
    format!("{:x}", digest.finalize())
}

#[derive(Serialize)]
pub(crate) struct Preview {
    pub(crate) token: String,
    pub(crate) kind: &'static str,
}

pub(crate) fn check(vram_gb: f64, now: &Result<Values, u32>, backup: Option<&Backup>, boot: u64) -> Option<Check> {
    let ours = backup.filter(|b| b.restorable(now));
    if let Some(ours) = ours {
        let mut check = if same_boot(ours.boot, boot) {
            let mut check = Check::new("vram", TITLE, Status::Info, "Raised. Restart Windows to apply it.");
            check.pending_restart = true;
            check
        } else {
            Check::new("vram", TITLE, Status::Ok, "Raised: Windows keeps less of your VRAM back.")
        };
        check.restore = true;
        return Some(check);
    }
    if !eight(vram_gb) {
        return None;
    }
    let now = now.as_ref().ok()?;
    if raised(*now) {
        return Some(Check::new("vram", TITLE, Status::Ok, "Already raised on this PC."));
    }
    wanted(*now).then(|| {
        Check::new("vram", TITLE, Status::Info, "Windows keeps part of your 8 GB back from every program. Some of it can go to the game.")
            .review("Raise it", true, true)
    })
}

fn refused(code: u32, other: HelperCode) -> HelperCode {
    if code == ACCESS_DENIED { HelperCode::AccessDenied } else { other }
}

/// Both values, or neither: what was there goes back if the second is refused.
fn put(store: &mut impl Store, from: Values, to: Values) -> Result<(), HelperCode> {
    for index in 0..2 {
        if let Err(code) = store.write(index, to[index]) {
            for (undo, value) in from.iter().enumerate().take(index) {
                let _ = store.write(undo, *value);
            }
            return Err(refused(code, HelperCode::WriteFailed));
        }
    }
    if store.read() == Ok(to) { Ok(()) } else { Err(HelperCode::VerifyFailed) }
}

pub(crate) fn apply_transaction(store: &mut impl Store, expected: &str, operation: &str, boot: u64) -> HelperCode {
    let before = match store.read() {
        Ok(before) => before,
        Err(code) => return refused(code, HelperCode::ReadFailed),
    };
    if !wanted(before) || fingerprint("apply", before) != expected {
        return HelperCode::Stale;
    }
    let mut backup = Backup { before, operation: operation.into(), state: BackupState::Pending, boot };
    if store.save_backup(&backup).is_err() || store.load_backup() != Ok(Some(backup.clone())) {
        return HelperCode::BackupFailed;
    }
    match put(store, before, TARGET.map(Some)) {
        Ok(()) => {
            backup.state = BackupState::Applied;
            if store.save_backup(&backup).is_ok() { HelperCode::Done } else { HelperCode::VerifyFailed }
        }
        Err(code) => code,
    }
}

pub(crate) fn restore_transaction(store: &mut impl Store, expected: &str) -> HelperCode {
    let Ok(Some(mut backup)) = store.load_backup() else { return HelperCode::NothingToRestore };
    if fingerprint("restore", backup.before) != expected {
        return HelperCode::Stale;
    }
    if !backup.restorable(&store.read()) {
        return HelperCode::Conflict;
    }
    match put(store, TARGET.map(Some), backup.before) {
        Ok(()) => {
            backup.state = BackupState::Restored;
            if store.save_backup(&backup).is_ok() { HelperCode::Done } else { HelperCode::VerifyFailed }
        }
        Err(code) => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Memory {
        now: Values,
        backup: Option<Backup>,
        refuse: Option<usize>,
    }

    impl Store for Memory {
        fn read(&mut self) -> Result<Values, u32> {
            Ok(self.now)
        }
        fn write(&mut self, index: usize, value: Option<u32>) -> Result<(), u32> {
            if self.refuse == Some(index) {
                return Err(ACCESS_DENIED);
            }
            self.now[index] = value;
            Ok(())
        }
        fn load_backup(&mut self) -> Result<Option<Backup>, u32> {
            Ok(self.backup.clone())
        }
        fn save_backup(&mut self, backup: &Backup) -> Result<(), u32> {
            self.backup = Some(backup.clone());
            Ok(())
        }
    }

    #[test]
    fn it_goes_in_and_comes_out_as_it_was() {
        for before in [[None, None], [Some(7), Some(4)], [None, Some(3)]] {
            let mut store = Memory { now: before, ..Default::default() };
            assert_eq!(apply_transaction(&mut store, "other", "ab", 9), HelperCode::Stale);
            assert_eq!(store.now, before);
            assert_eq!(apply_transaction(&mut store, &fingerprint("apply", before), "ab", 9), HelperCode::Done);
            assert_eq!(store.now, [Some(5), Some(3)]);
            assert_eq!(restore_transaction(&mut store, &fingerprint("restore", before)), HelperCode::Done);
            assert_eq!(store.now, before);
            assert_eq!(restore_transaction(&mut store, &fingerprint("restore", before)), HelperCode::Conflict);
        }
    }

    #[test]
    fn a_refused_second_value_takes_the_first_back() {
        let mut store = Memory { refuse: Some(1), ..Default::default() };
        assert_eq!(apply_transaction(&mut store, &fingerprint("apply", [None; 2]), "ab", 9), HelperCode::AccessDenied);
        assert_eq!(store.now, [None; 2]);
        assert!(!store.backup.unwrap().restorable(&Ok([None; 2])));
    }

    #[test]
    fn it_is_offered_on_8_gb_and_never_takes_room_away() {
        let offered = |gb, now| check(gb, &Ok(now), None, 9).map(|c| (c.status, c.review.is_some()));
        assert_eq!(offered(7.7, [None; 2]), Some((Status::Info, true)));
        assert_eq!(offered(7.7, [Some(5), Some(3)]), Some((Status::Ok, false)));
        assert_eq!(offered(7.7, [Some(3), Some(2)]), Some((Status::Ok, false)));
        assert_eq!(offered(7.7, [Some(3), Some(4)]), None);
        assert_eq!(offered(11.9, [None; 2]), None);
        assert_eq!(offered(5.9, [None; 2]), None);
        let ours = Backup { before: [None; 2], operation: "ab".into(), state: BackupState::Applied, boot: 9 };
        let after = |boot| check(11.9, &Ok(TARGET.map(Some)), Some(&ours), boot).map(|c| (c.pending_restart, c.restore));
        assert_eq!(after(9), Some((true, true)));
        assert_eq!(after(90_000), Some((false, true)));
    }
}
