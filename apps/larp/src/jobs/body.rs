mod boxes;
mod conditions;
mod groups;
mod lots;
mod marks;
mod models;
mod pose;
mod view;

pub(super) use lots::displaced;
pub(super) use marks::listed;

use crate::jobs::port::replace::ReplaceError;

pub(super) fn install(fast_simulation: bool) -> Result<(), ReplaceError> {
    marks::install(fast_simulation)?;
    boxes::install()?;
    models::install();
    lots::install();
    conditions::install();
    groups::install()
}

/// Compared with the game's own ([`super::GROUPS`]).
pub(super) fn checked() -> Result<(), ReplaceError> {
    pose::install()
}
