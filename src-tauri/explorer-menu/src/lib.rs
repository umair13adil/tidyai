//! The "Open in TidyAI" entry in File Explorer's menu for a folder.
//!
//! A Microsoft Store app can't add this through the registry as the installer does.
//! Windows loads this library in a separate process instead, so a problem here can't
//! take File Explorer down. It only starts tidy.exe with the folder's path.
#![cfg(windows)]
#![allow(non_snake_case)]

use std::{ffi::c_void, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    Win32::{
        Foundation::{
            CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOTIMPL, E_POINTER,
            HINSTANCE, HMODULE, S_FALSE, S_OK,
        },
        System::{
            Com::{CoTaskMemFree, IBindCtx, IClassFactory, IClassFactory_Impl},
            LibraryLoader::GetModuleFileNameW,
            SystemServices::DLL_PROCESS_ATTACH,
        },
        UI::Shell::{
            ECF_DEFAULT, ECS_ENABLED, ECS_HIDDEN, IEnumExplorerCommand, IExplorerCommand,
            IExplorerCommand_Impl, IShellItemArray, SHStrDupW, SIGDN_FILESYSPATH,
        },
    },
    core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, Interface, PWSTR, Ref, Result, implement},
};

/// Also in msix/AppxManifest.xml.
const CLASS: GUID = GUID::from_u128(0xED6B5F36DDAD4524909DF5258DD42C38);

static MODULE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// tidy.exe is next to this library in the package.
fn app_path() -> Option<PathBuf> {
    let mut name = vec![0u16; 32_768];
    let module = HMODULE(*MODULE.get()? as *mut c_void);
    // SAFETY: Windows gave us this handle, and it stays valid while we are loaded.
    let len = unsafe { GetModuleFileNameW(Some(module), &mut name) } as usize;
    let library = PathBuf::from(std::ffi::OsString::from_wide(&name[..len]));
    Some(library.with_file_name("tidy.exe"))
}

/// The folder that was clicked. None unless exactly one real folder is selected.
fn folder(items: Ref<IShellItemArray>) -> Option<PathBuf> {
    let items = items.ok().ok()?;
    // SAFETY: Explorer passes a valid list, and the name is freed after it is copied.
    unsafe {
        if items.GetCount().ok()? != 1 {
            return None;
        }
        let name = items
            .GetItemAt(0)
            .ok()?
            .GetDisplayName(SIGDN_FILESYSPATH)
            .ok()?;
        let path = PathBuf::from(std::ffi::OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Some(path)
    }
}

#[implement(IExplorerCommand)]
struct OpenInTidyAI;

impl IExplorerCommand_Impl for OpenInTidyAI_Impl {
    fn GetTitle(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        // SAFETY: the text outlives the call. Explorer frees the copy.
        unsafe { SHStrDupW(&HSTRING::from("Open in TidyAI")) }
    }

    fn GetIcon(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        let app = app_path().ok_or(E_FAIL)?;
        // SAFETY: as in GetTitle.
        unsafe { SHStrDupW(&HSTRING::from(app.as_path())) }
    }

    fn GetToolTip(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLASS)
    }

    fn GetState(&self, items: Ref<IShellItemArray>, _ok_to_be_slow: BOOL) -> Result<u32> {
        let state = if folder(items).is_some() {
            ECS_ENABLED
        } else {
            ECS_HIDDEN
        };
        Ok(state.0 as u32)
    }

    fn Invoke(&self, items: Ref<IShellItemArray>, _context: Ref<IBindCtx>) -> Result<()> {
        let folder = folder(items).ok_or(E_FAIL)?;
        let app = app_path().ok_or(E_FAIL)?;
        std::process::Command::new(app).arg(folder).spawn()?;
        Ok(())
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        id: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let command: IExplorerCommand = OpenInTidyAI.into();
        // SAFETY: COM passes valid pointers.
        unsafe { command.query(id, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Called by Windows with its own module handle.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(module: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        let _ = MODULE.set(module.0 as usize);
    }
    true.into()
}

/// # Safety
/// Called by COM with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    id: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || id.is_null() || object.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked above.
    unsafe {
        if *class != CLASS {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        factory.query(id, object)
    }
}

/// The process that hosts this library ends by itself, so it is never unloaded early.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if MODULE.get().is_some() {
        S_FALSE
    } else {
        S_OK
    }
}
