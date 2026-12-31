//! Explorer supplies the file selection and menu handles. The handler keeps each
//! menu's rule names, actions, and destinations for verification after a click.

use crate::{
    com_result, mouzi, mouzi::MenuRule, progress::invocation_work_area, strings::Strings, wide,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{CF_HDROP, ReleaseStgMedium};
use windows::Win32::System::Registry::HKEY;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_DEFAULTONLY, CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX,
    DragQueryFileW, HDROP, IContextMenu, IContextMenu_Impl, IShellExtInit, IShellExtInit_Impl,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, InsertMenuW, MF_BYPOSITION, MF_GRAYED,
    MF_POPUP, MF_STRING,
};
use windows::core::{HRESULT, PCWSTR, PSTR, Ref, Result, implement};

#[derive(Default)]
struct State {
    paths: Arc<[String]>,
    menu: Option<MenuSelection>,
}

struct MenuSelection {
    executable: PathBuf,
    strings: Strings,
    rules: Vec<MenuRule>,
}

#[implement(IContextMenu, IShellExtInit)]
#[derive(Default)]
pub(crate) struct ContextMenu(Mutex<State>);

impl IShellExtInit_Impl for ContextMenu_Impl {
    fn Initialize(
        &self,
        _folder: *const ITEMIDLIST,
        data: Ref<'_, IDataObject>,
        _key: HKEY,
    ) -> Result<()> {
        com_result(|| {
            let mut state = self.0.lock().unwrap();
            *state = State::default();
            drop(state);
            let paths = selected_paths(data.as_ref().ok_or(E_FAIL)?)?;
            if paths.is_empty() {
                return Err(E_FAIL.into());
            }
            self.0.lock().unwrap().paths = Arc::from(paths);
            Ok(())
        })
    }
}

impl IContextMenu_Impl for ContextMenu_Impl {
    fn QueryContextMenu(
        &self,
        menu: HMENU,
        position: u32,
        first_id: u32,
        last_id: u32,
        flags: u32,
    ) -> HRESULT {
        // Explorer reads the number of reserved command IDs from the low word.
        com_result(|| self.populate_menu(menu, position, first_id, last_id, flags))
            .map_or_else(|error| error.code(), |count| HRESULT(i32::from(count)))
    }

    fn InvokeCommand(&self, info: *const CMINVOKECOMMANDINFO) -> Result<()> {
        com_result(|| {
            // SAFETY: COM supplies a readable command header when the pointer is non-null.
            if info.is_null() || unsafe { (*info).cbSize } < size_of::<CMINVOKECOMMANDINFO>() as u32
            {
                return Err(E_INVALIDARG.into());
            }
            // The numeric verb is an offset in the menu's rule list. Explorer can
            // also pass a string pointer, which this handler rejects.
            // SAFETY: The size check above covers lpVerb, which we read as a value.
            let verb = unsafe { (*info).lpVerb.0 as usize };
            if verb > u16::MAX as usize {
                return Err(E_FAIL.into());
            }
            let state = self.0.lock().unwrap();
            let menu = state.menu.as_ref().ok_or(E_FAIL)?;
            let rule = menu.rules.get(verb).ok_or(E_FAIL)?.clone();
            let executable = menu.executable.clone();
            let strings = menu.strings;
            let paths = Arc::clone(&state.paths);
            drop(state);
            // SAFETY: The base header covers hwnd and fMask. The extended size
            // and the point flag indicate when Explorer supplied ptInvoke.
            let (owner, point) = unsafe {
                let point = ((*info).cbSize >= size_of::<CMINVOKECOMMANDINFOEX>() as u32
                    && (*info).fMask & CMIC_MASK_PTINVOKE != 0)
                    .then(|| (*info.cast::<CMINVOKECOMMANDINFOEX>()).ptInvoke);
                ((*info).hwnd, point)
            };
            let work_area = invocation_work_area(owner, point);
            // If Mouzi closed or another installation appeared, the old menu no
            // longer identifies a unique running installation. A valid action
            // runs with owned data on a worker so Explorer can return at once.
            if mouzi::is_unique_executable(&executable) {
                thread::Builder::new()
                    .name("Mouzi apply rule".into())
                    .spawn(move || {
                        mouzi::apply_rule(&executable, &rule, &paths, strings, work_area);
                    })
                    .map_err(|_| E_FAIL)?;
            }
            Ok(())
        })
    }

    fn GetCommandString(
        &self,
        _id: usize,
        _flags: u32,
        _reserved: *const u32,
        _name: PSTR,
        _max: u32,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl ContextMenu_Impl {
    fn populate_menu(
        &self,
        menu: HMENU,
        position: u32,
        first_id: u32,
        last_id: u32,
        flags: u32,
    ) -> Result<u16> {
        if flags & CMF_DEFAULTONLY != 0 {
            return Ok(0);
        }
        if menu.is_invalid() || first_id > last_id {
            return Err(E_INVALIDARG.into());
        }
        let mut state = self.0.lock().unwrap();
        state.menu = None;
        if state.paths.is_empty() {
            return Ok(0);
        }
        // Keep the lock scoped to snapshots of the per-instance state. The rule
        // lookup can wait for a worker, and the Shell owns the menu handles.
        let paths = Arc::clone(&state.paths);
        drop(state);
        let Some(executable) = mouzi::find_unique_executable() else {
            return Ok(0);
        };
        // A timeout without a cached result hides the submenu. An empty result
        // still displays the disabled message below.
        let Some(menu_rules) = mouzi::load_menu_rules(&executable) else {
            return Ok(0);
        };
        if !mouzi::is_unique_executable(&executable) {
            return Ok(0);
        }

        let language = mouzi::read_language(&executable);
        let strings = Strings::for_language(language.as_deref());
        let available =
            (u64::from(last_id) - u64::from(first_id) + 1).min(u64::from(u16::MAX)) as usize;
        let rules: Vec<_> = menu_rules.iter().take(available).cloned().collect();
        let submenu = PopupMenu(unsafe { CreatePopupMenu()? });
        let command_count = if rules.is_empty() {
            let label = wide(strings.get("noActiveRules"));
            // SAFETY: The submenu is owned here and the UTF-16 label lives through the call.
            unsafe {
                AppendMenuW(
                    submenu.0,
                    MF_STRING | MF_GRAYED,
                    first_id as usize,
                    PCWSTR(label.as_ptr()),
                )?
            };
            1
        } else {
            for (offset, rule) in rules.iter().enumerate() {
                // Escape Windows menu mnemonics for display. Keep the saved rule name
                // in the command list so Mouzi receives the exact name on a click.
                let label = wide(&rule.name.replace('&', "&&"));
                // SAFETY: The submenu and the UTF-16 label are valid for this call.
                unsafe {
                    AppendMenuW(
                        submenu.0,
                        MF_STRING,
                        first_id as usize + offset,
                        PCWSTR(label.as_ptr()),
                    )?
                };
            }
            rules.len() as u16
        };

        let mut state = self.0.lock().unwrap();
        // A new selection may have arrived while this menu was waiting for rules.
        if !Arc::ptr_eq(&state.paths, &paths) {
            return Ok(0);
        }
        let label = wide(strings.get("applyRuleMenu"));
        // SAFETY: Explorer lends the parent handle for this callback. The submenu
        // and label remain valid through insertion.
        unsafe {
            InsertMenuW(
                menu,
                position,
                MF_BYPOSITION | MF_POPUP | MF_STRING,
                submenu.0.0 as usize,
                PCWSTR(label.as_ptr()),
            )?
        };
        std::mem::forget(submenu); // The parent menu now owns it.
        state.menu = Some(MenuSelection {
            executable,
            strings,
            rules,
        });
        Ok(command_count)
    }
}

struct PopupMenu(HMENU);

impl Drop for PopupMenu {
    fn drop(&mut self) {
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

struct DropMedium(STGMEDIUM);

impl Drop for DropMedium {
    fn drop(&mut self) {
        // SAFETY: GetData transferred this medium, which we release once after use.
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

pub(crate) fn selected_paths(data: &IDataObject) -> Result<Vec<String>> {
    // CF_HDROP carries all selected filesystem paths. Copy them while the shell
    // data is valid so a worker can run the rule after the menu closes.
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    };
    // SAFETY: The borrowed IDataObject and the requested format live through GetData.
    let medium = DropMedium(unsafe { data.GetData(&format)? });
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return Err(E_FAIL.into());
    }
    // SAFETY: TYMED_HGLOBAL selects hGlobal. DropMedium keeps it alive while we read it.
    let drop = HDROP(unsafe { medium.0.u.hGlobal.0 });
    if drop.is_invalid() {
        return Err(E_FAIL.into());
    }
    let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
    let mut paths = Vec::new();
    for index in 0..count {
        let length = unsafe { DragQueryFileW(drop, index, None) };
        if length == 0 {
            continue;
        }
        let mut buffer = vec![0; length as usize + 1];
        let written = unsafe { DragQueryFileW(drop, index, Some(&mut buffer)) };
        if written > 0 {
            paths.push(String::from_utf16_lossy(&buffer[..written as usize]));
        }
    }
    Ok(paths)
}
