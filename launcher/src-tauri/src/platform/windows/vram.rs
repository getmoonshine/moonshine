//! The registry of `pcsetup::vram`: two values for the elevated helper to write, for everyone to read.

use super::pagefile::{create_key, delete_raw, load_record, read_raw, save_record, write_raw};
use crate::pcsetup::pagefile::{RawValue, WriteError};
use crate::pcsetup::vram::{Backup, Store, Values};
use windows::Win32::Foundation::ERROR_INVALID_DATA;
use windows::Win32::System::Registry::REG_DWORD;
use windows::core::{PCWSTR, w};

const KEY: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers\MemoryManager");
const NAMES: [PCWSTR; 2] = [w!("VideoMemoryFragmentationBuffer"), w!("ProcessBudgetCapBuffer")];
const BACKUP: PCWSTR = w!("VramLimit");

pub(crate) fn read() -> Result<Values, u32> {
    let one = |name| match read_raw(KEY, name)? {
        RawValue::Absent => Ok(None),
        RawValue::Present { kind, bytes } if kind == REG_DWORD.0 && bytes.len() == 4 => {
            Ok(Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])))
        }
        RawValue::Present { .. } => Err(ERROR_INVALID_DATA.0),
    };
    Ok([one(NAMES[0])?, one(NAMES[1])?])
}

pub(crate) fn load_backup() -> Result<Option<Backup>, u32> {
    load_record(BACKUP)
}

/// For the elevated helper only.
pub(crate) struct Registry;

impl Store for Registry {
    fn read(&mut self) -> Result<Values, u32> {
        read()
    }
    fn write(&mut self, index: usize, value: Option<u32>) -> Result<(), u32> {
        let done = match value {
            Some(value) => {
                create_key(KEY)?;
                write_raw(KEY, NAMES[index], REG_DWORD.0, &value.to_le_bytes())
            }
            None => delete_raw(KEY, NAMES[index]),
        };
        // (One that landed and was not flushed is read again after.)
        match done {
            Err(WriteError::Rejected(code)) => Err(code),
            Ok(()) | Err(WriteError::Unflushed(_)) => Ok(()),
        }
    }
    fn load_backup(&mut self) -> Result<Option<Backup>, u32> {
        load_backup()
    }
    fn save_backup(&mut self, backup: &Backup) -> Result<(), u32> {
        save_record(BACKUP, backup)
    }
}
