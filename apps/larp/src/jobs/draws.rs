mod exact;
mod order;

use crate::jobs::port::replace::ReplaceError;

pub(super) fn install() -> Result<(), ReplaceError> {
    order::install()
}
