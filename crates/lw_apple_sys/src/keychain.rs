//! Generic passwords stored in Keychain Services. macOS uses the login keychain because
//! the app's Developer ID and ad-hoc builds do not carry a provisioned application identifier.
use crate::bookmarks::failure;
use std::ffi::{CStr, CString, c_char};
use std::{io, ptr};

unsafe extern "C" {
    fn lw_keychain_store(
        service: *const c_char,
        account: *const c_char,
        secret: *const c_char,
        error: *mut *mut c_char,
    ) -> i32;
    fn lw_keychain_load(
        service: *const c_char,
        account: *const c_char,
        allow_prompt: i32,
        secret: *mut *mut c_char,
        error: *mut *mut c_char,
    ) -> i32;
    fn lw_keychain_delete(
        service: *const c_char,
        account: *const c_char,
        error: *mut *mut c_char,
    ) -> i32;
    fn lw_free_string(text: *mut c_char);
}

/// Store or replace a generic password for this service and account.
pub fn store(service: &str, account: &str, secret: &str) -> io::Result<()> {
    let (service, account, secret) = (argument(service)?, argument(account)?, argument(secret)?);
    let mut error = ptr::null_mut();
    let status = unsafe {
        lw_keychain_store(
            service.as_ptr(),
            account.as_ptr(),
            secret.as_ptr(),
            &mut error,
        )
    };
    if status != 1 {
        return Err(failure(error));
    }
    Ok(())
}

/// Load the password, returning None when this service and account have no item.
pub fn load(service: &str, account: &str) -> io::Result<Option<String>> {
    load_with_prompt(service, account, true)
}

/// Background callers can surface authentication failures without opening a Keychain prompt.
pub fn load_with_prompt(
    service: &str,
    account: &str,
    allow_prompt: bool,
) -> io::Result<Option<String>> {
    let (service, account) = (argument(service)?, argument(account)?);
    let mut secret = ptr::null_mut();
    let mut error = ptr::null_mut();
    let status = unsafe {
        lw_keychain_load(
            service.as_ptr(),
            account.as_ptr(),
            i32::from(allow_prompt),
            &mut secret,
            &mut error,
        )
    };
    if status != 1 {
        return Err(failure(error));
    }
    if secret.is_null() {
        return Ok(None);
    }
    let result = unsafe { CStr::from_ptr(secret) }
        .to_str()
        .map(str::to_owned);
    unsafe { lw_free_string(secret) };
    result
        .map(Some)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

/// Delete the password if it exists.
pub fn delete(service: &str, account: &str) -> io::Result<()> {
    let (service, account) = (argument(service)?, argument(account)?);
    let mut error = ptr::null_mut();
    let status = unsafe { lw_keychain_delete(service.as_ptr(), account.as_ptr(), &mut error) };
    if status != 1 {
        return Err(failure(error));
    }
    Ok(())
}

fn argument(text: &str) -> io::Result<CString> {
    CString::new(text).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Keychain argument contains NUL",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_interior_nul_before_accessing_keychain() {
        for error in [
            store("service", "account", "secret\0text").unwrap_err(),
            load("service\0name", "account").unwrap_err(),
            delete("service", "account\0name").unwrap_err(),
        ] {
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }
}
