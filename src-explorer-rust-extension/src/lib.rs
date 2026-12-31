#![cfg(windows)]

//! Windows Explorer loads this DLL to show Mouzi's rules for the current file
//! selection. The handler builds the menu and passes the chosen rule and files
//! to the running installation's command-line interface. Mouzi applies the rule.

mod handler;
mod mouzi;
mod progress;
mod strings;
#[cfg(test)]
mod tests;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, S_FALSE,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::UI::Shell::IContextMenu;
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

// Matches the CLSID that install.ps1 registers for the current user.
const CLASS_ID: GUID = GUID::from_u128(0x9fe0c3fa_54b6_4c57_a318_e58f5330e335);

// Report Rust panics as E_FAIL at the COM boundary so they cannot unwind into Explorer.
fn com_result<T>(operation: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|_| Err(E_FAIL.into()))
}

#[implement(IClassFactory)]
struct ClassFactory;

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        iid: *const GUID,
        result: *mut *mut c_void,
    ) -> Result<()> {
        com_result(|| {
            if result.is_null() || iid.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: COM supplies writable output storage and a readable interface ID.
            unsafe { result.write(std::ptr::null_mut()) };
            if outer.as_ref().is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let handler: IContextMenu = handler::ContextMenu::default().into();
            // SAFETY: The object and the COM caller's arguments are valid for this query.
            unsafe { handler.query(iid, result).ok() }
        })
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    result: *mut *mut c_void,
) -> HRESULT {
    com_result(|| {
        if result.is_null() || class.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: COM supplies readable IDs and writable output storage for this call.
        unsafe { result.write(std::ptr::null_mut()) };
        if unsafe { *class } != CLASS_ID {
            return Err(CLASS_E_CLASSNOTAVAILABLE.into());
        }
        let factory: IClassFactory = ClassFactory.into();
        // SAFETY: The object and the COM caller's arguments are valid for this query.
        unsafe { factory.query(iid, result).ok() }
    })
    .into()
}

#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    // Keep the Explorer-local rule cache and native worker/UI code loaded for the
    // lifetime of the host. A restart releases old, versioned installations.
    S_FALSE
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
