mod pending;
mod tracks;

use crate::jobs::port::replace::ReplaceError;

pub(super) fn install() -> Result<(), ReplaceError> {
    tracks::install()?;
    pending::install()
}
