use super::*;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{E_INVALIDARG, S_OK};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDataObject,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_DEFAULTONLY, ILFindLastID, IShellExtInit, SHCreateDataObject, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::HMENU;
use windows::core::PCWSTR;

fn class_factory() -> IClassFactory {
    let mut result = std::ptr::null_mut();
    let status = unsafe { DllGetClassObject(&CLASS_ID, &IClassFactory::IID, &mut result) };
    assert_eq!(status, S_OK);
    assert!(!result.is_null());
    unsafe { IClassFactory::from_raw(result) }
}

#[test]
fn class_factory_exposes_both_shell_interfaces() {
    let mut result = std::ptr::null_mut();
    assert_eq!(
        unsafe { DllGetClassObject(&GUID::zeroed(), &IClassFactory::IID, &mut result) },
        CLASS_E_CLASSNOTAVAILABLE
    );
    assert!(result.is_null());

    let menu: IContextMenu = unsafe { class_factory().CreateInstance(None::<&IUnknown>) }.unwrap();
    let init = menu.cast::<IShellExtInit>().unwrap();
    assert_eq!(
        menu.cast::<IUnknown>().unwrap(),
        init.cast::<IUnknown>().unwrap()
    );
    assert_eq!(
        unsafe { menu.QueryContextMenu(HMENU::default(), 0, 0, 0, CMF_DEFAULTONLY) },
        S_OK
    );
    assert_eq!(
        unsafe { menu.InvokeCommand(std::ptr::null()) }
            .unwrap_err()
            .code(),
        E_INVALIDARG
    );
    assert_eq!(DllCanUnloadNow(), S_FALSE);
}

struct Apartment;

impl Apartment {
    fn new() -> Self {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        Self
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct ItemId(*mut ITEMIDLIST);

impl ItemId {
    fn from_path(path: &Path) -> Self {
        let name = wide(&path.to_string_lossy());
        let mut item = Self(std::ptr::null_mut());
        unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut item.0, 0, None) }.unwrap();
        item
    }
}

impl Drop for ItemId {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

#[test]
fn shell_data_object_preserves_multiple_unicode_paths() {
    let _apartment = Apartment::new();
    let directory = tempfile::tempdir().unwrap();
    let paths = [
        directory.path().join("Rechnung & Notiz.txt"),
        directory.path().join("旅行 №2.txt"),
    ];
    for path in &paths {
        std::fs::write(path, []).unwrap();
    }
    let parent = ItemId::from_path(directory.path());
    let items = paths.each_ref().map(|path| ItemId::from_path(path));
    let children = items
        .each_ref()
        .map(|item| unsafe { ILFindLastID(item.0).cast_const() });
    let data: IDataObject =
        unsafe { SHCreateDataObject(Some(parent.0), Some(&children), None::<&IDataObject>) }
            .unwrap();
    let init: IShellExtInit = unsafe { class_factory().CreateInstance(None::<&IUnknown>) }.unwrap();
    unsafe { init.Initialize(None, &data, None).unwrap() };
    let actual = handler::selected_paths(&data).unwrap();
    assert_eq!(
        actual,
        paths.map(|path| path.to_string_lossy().into_owned())
    );
}

#[test]
fn strings_use_requested_pack_and_keep_literal_rule_names() {
    let german = strings::Strings::for_language(Some("dE"));
    let english = strings::Strings::for_language(Some("unavailable"));
    assert_ne!(german.get("applyRuleMenu"), english.get("applyRuleMenu"));
    let message = english.format("applyingRule", &["A & B {1}", "2"]);
    assert!(message.contains("A & B {1}"));
    assert!(message.contains("(2)"));
}

#[test]
#[ignore = "requires an already running Mouzi and reads its rule list"]
fn running_mouzi_supplies_the_classic_menu() {
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, DestroyMenu, GetMenuItemCount, GetMenuState, GetMenuStringW, GetSubMenu,
        MF_BYPOSITION, MF_GRAYED,
    };
    use windows::core::s;

    let path = PathBuf::from(std::env::var_os("MOUZI_EXPLORER_SMOKE_EXE").unwrap());
    assert!(mouzi::is_unique_executable(&path));
    let rules = mouzi::run_rule_list(&path, mouzi::RULE_LIST_TIMEOUT_MS)
        .expect("Mouzi answered within the lookup timeout");
    let _apartment = Apartment::new();
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("Smoke test.txt");
    std::fs::write(&file, []).unwrap();
    let parent = ItemId::from_path(directory.path());
    let item = ItemId::from_path(&file);
    let child = unsafe { ILFindLastID(item.0).cast_const() };
    let data: IDataObject =
        unsafe { SHCreateDataObject(Some(parent.0), Some(&[child]), None::<&IDataObject>) }
            .unwrap();
    let dll = PathBuf::from(std::env::var_os("MOUZI_EXPLORER_SMOKE_DLL").unwrap());
    let dll = wide(&dll.to_string_lossy());
    let module = unsafe {
        LoadLibraryExW(
            PCWSTR(dll.as_ptr()),
            None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .unwrap()
    };
    type Export = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
    let function = unsafe { GetProcAddress(module, s!("DllGetClassObject")).unwrap() };
    let factory_export =
        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Export>(function) };
    let mut factory = std::ptr::null_mut();
    unsafe {
        factory_export(&CLASS_ID, &IClassFactory::IID, &mut factory)
            .ok()
            .unwrap()
    };
    let factory = unsafe { IClassFactory::from_raw(factory) };
    let menu: IContextMenu = unsafe { factory.CreateInstance(None::<&IUnknown>).unwrap() };
    unsafe {
        menu.cast::<IShellExtInit>()
            .unwrap()
            .Initialize(None, &data, None)
            .unwrap()
    };

    let popup = unsafe { CreatePopupMenu().unwrap() };
    let command_count = unsafe { menu.QueryContextMenu(popup, 0, 1, 200, 0) };
    let items = unsafe { GetMenuItemCount(Some(popup)) };
    let submenu = unsafe { GetSubMenu(popup, 0) };
    assert!(!submenu.is_invalid());
    let first_state = unsafe { GetMenuState(submenu, 0, MF_BYPOSITION) };
    let label_length = unsafe { GetMenuStringW(submenu, 0, None, MF_BYPOSITION) };
    let mut label = vec![0; label_length as usize + 1];
    let length = unsafe { GetMenuStringW(submenu, 0, Some(&mut label), MF_BYPOSITION) };
    unsafe { DestroyMenu(popup).unwrap() };
    assert_eq!(command_count.0, rules.len().clamp(1, 200) as i32);
    assert_eq!(items, 1);
    if let Some(rule) = rules.first() {
        assert_eq!(
            String::from_utf16_lossy(&label[..length as usize]),
            rule.name.replace('&', "&&")
        );
    } else {
        assert_ne!(first_state & MF_GRAYED.0, 0);
    }
}
