//! The only persistent key material in the profile is a DPAPI blob (Windows)
//! or the random account ID of an OS keyring item. Never recreate a missing item.

use crate::{Error, Result};
use ring::rand::{SecureRandom, SystemRandom};
use zeroize::Zeroizing;

pub(super) fn unavailable() -> Error {
    Error::Other("Cannot unlock local history. Check the original device account and unlock its key store. Keep the history and key files together.".into())
}

pub(super) fn provision() -> Result<Vec<u8>> {
    let mut keys = Zeroizing::new([0u8; 64]);
    SystemRandom::new()
        .fill(keys.as_mut())
        .map_err(|_| unavailable())?;
    let handle = platform::save(&keys[..])?;
    // Check that the OS can return the same keys before touching any history.
    if platform::load(&handle)?[..] != keys[..] {
        return Err(unavailable());
    }
    Ok(handle)
}

pub(super) use platform::load;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod platform {
    use super::*;
    use uuid::Uuid;

    fn entry(id: Uuid) -> Result<keyring::Entry> {
        keyring::Entry::new("com.spillerstech.tuldmi.history.v1", &id.to_string())
            .map_err(|_| unavailable())
    }

    pub(super) fn save(keys: &[u8]) -> Result<Vec<u8>> {
        let id = Uuid::new_v4();
        entry(id)?.set_secret(keys).map_err(|_| unavailable())?;
        Ok(id.as_bytes().to_vec())
    }

    pub(in crate::storage) fn load(handle: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let id = Uuid::from_slice(handle).map_err(|_| unavailable())?;
        entry(id)?
            .get_secret()
            .map(Zeroizing::new)
            .map_err(|_| unavailable())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;

    fn dpapi(bytes: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into().map_err(|_| unavailable())?,
            pbData: bytes.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        // SAFETY: DPAPI reads input synchronously. On success it returns a LocalAlloc
        // buffer with cbData bytes, owned here until LocalFree. Use current-user scope.
        unsafe {
            let ok = if protect {
                CryptProtectData(
                    &input,
                    null(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            };
            if ok == 0 || output.pbData.is_null() {
                return Err(unavailable());
            }
            let data = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
            let copy = Zeroizing::new(data.to_vec());
            data.zeroize();
            LocalFree(output.pbData.cast());
            Ok(copy)
        }
    }

    pub(super) fn save(keys: &[u8]) -> Result<Vec<u8>> {
        Ok(dpapi(keys, true)?.to_vec())
    }

    pub(in crate::storage) fn load(handle: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        dpapi(handle, false)
    }
}

// Android owns persistence in VisitStore. No desktop persistence on unsupported targets.
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod platform {
    use super::*;
    pub(super) fn save(_: &[u8]) -> Result<Vec<u8>> {
        Err(unavailable())
    }
    pub(in crate::storage) fn load(_: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        Err(unavailable())
    }
}
