#![allow(non_snake_case)] // COM method and export names

use serde::Deserialize;
use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::Command as Process;
use std::sync::atomic::{AtomicPtr, Ordering};
use windows::core::{implement, Error, Interface, Ref, Result, BOOL, GUID, HRESULT, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx, IClassFactory, IClassFactory_Impl};
use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::Shell::*;

/// The commands, one COM class each. The ids are also in
/// `packaging/shell/AppxManifest.xml`.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Paste,
    MoveHere,
    CopyTo,
    MoveTo,
}

const CLASSES: [(GUID, Kind); 4] = [
    (
        GUID::from_u128(0xB994ADEF_0219_4131_B497_46A5E245F3AE),
        Kind::Paste,
    ),
    (
        GUID::from_u128(0xB13DCB69_4C1C_406B_8F0E_88207147B4CA),
        Kind::MoveHere,
    ),
    (
        GUID::from_u128(0x7CE8B22A_302D_4201_9AAD_8F8686F6156F),
        Kind::CopyTo,
    ),
    (
        GUID::from_u128(0xF43EA6FB_5808_4B7B_AD93_832DC528BF61),
        Kind::MoveTo,
    ),
];

static MODULE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// copyit.exe, next to this DLL.
fn exe() -> PathBuf {
    let mut buf = [0u16; 32768];
    let module = HMODULE(MODULE.load(Ordering::Relaxed));
    let n = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
    let dll = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    dll.with_file_name("copyit.exe")
}

/// The two settings the menu needs, read from copyIT's settings file.
#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    lang: String,
    context_menu: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            lang: "auto".into(),
            context_menu: true,
        }
    }
}

fn settings() -> Settings {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return Settings::default();
    };
    let file = PathBuf::from(appdata)
        .join("io.github.saeedoo09.copyit")
        .join("settings.json");
    std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn arabic(lang: &str) -> bool {
    match lang {
        "ar" => true,
        "en" => false,
        _ => {
            use windows::Win32::Globalization::GetUserDefaultUILanguage;
            const LANG_ARABIC: u16 = 0x01;
            (unsafe { GetUserDefaultUILanguage() } & 0x3ff) == LANG_ARABIC
        }
    }
}

fn title(kind: Kind, ar: bool) -> &'static str {
    match (kind, ar) {
        (Kind::Paste, true) => "لصق باستخدام copyIT",
        (Kind::MoveHere, true) => "نقل إلى هنا باستخدام copyIT",
        (Kind::CopyTo, true) => "نسخ إلى… باستخدام copyIT",
        (Kind::MoveTo, true) => "نقل إلى… باستخدام copyIT",
        (Kind::Paste, false) => "Paste with copyIT",
        (Kind::MoveHere, false) => "Move here with copyIT",
        (Kind::CopyTo, false) => "Copy to… with copyIT",
        (Kind::MoveTo, false) => "Move to… with copyIT",
    }
}

/// A string Explorer frees itself (with CoTaskMemFree).
fn dup(s: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
    unsafe { SHStrDupW(windows::core::PCWSTR(wide.as_ptr())) }
}

fn paths(items: Option<&IShellItemArray>) -> Vec<PathBuf> {
    let Some(items) = items else {
        return vec![];
    };
    let mut out = vec![];
    unsafe {
        let n = items.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(item) = items.GetItemAt(i) else {
                continue;
            };
            let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
                continue;
            };
            if let Ok(s) = name.to_string() {
                out.push(PathBuf::from(s));
            }
            CoTaskMemFree(Some(name.0 as *const c_void));
        }
    }
    out
}

#[implement(IExplorerCommand)]
struct Command(Kind);

impl IExplorerCommand_Impl for Command_Impl {
    fn GetTitle(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        dup(title(self.0, arabic(&settings().lang)))
    }

    fn GetIcon(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        dup(&format!("\"{}\",0", exe().display()))
    }

    fn GetToolTip(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLASSES.iter().find(|(_, k)| *k == self.0).unwrap().0)
    }

    fn GetState(&self, _items: Ref<IShellItemArray>, _slow: BOOL) -> Result<u32> {
        let shown = settings().context_menu
            && match self.0 {
                // Pasting needs files on the clipboard.
                Kind::Paste | Kind::MoveHere => unsafe {
                    IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok()
                },
                Kind::CopyTo | Kind::MoveTo => true,
            };
        Ok(if shown { ECS_ENABLED.0 } else { ECS_HIDDEN.0 } as u32)
    }

    fn Invoke(&self, items: Ref<IShellItemArray>, _bind: Ref<IBindCtx>) -> Result<()> {
        let paths = paths(items.as_ref());
        if paths.is_empty() {
            return Ok(());
        }
        let mut cmd = Process::new(exe());
        match self.0 {
            Kind::Paste => cmd.arg("paste").arg(&paths[0]),
            Kind::MoveHere => cmd.arg("paste").arg("--move").arg(&paths[0]),
            Kind::CopyTo => cmd.arg("copy-to").args(&paths),
            Kind::MoveTo => cmd.arg("move-to").args(&paths),
        };
        cmd.spawn().map(|_| ()).map_err(|_| Error::from(E_FAIL))
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IClassFactory)]
struct Factory(Kind);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<windows::core::IUnknown>,
        iid: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let cmd: IExplorerCommand = Command(self.0).into();
        unsafe { cmd.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

#[no_mangle]
extern "system" fn DllMain(module: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module.0, Ordering::Relaxed);
    }
    TRUE
}

#[no_mangle]
unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() || clsid.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    match CLASSES.iter().find(|(id, _)| *id == *clsid) {
        Some((_, kind)) => {
            let factory: IClassFactory = Factory(*kind).into();
            factory.query(iid, out)
        }
        None => CLASS_E_CLASSNOTAVAILABLE,
    }
}

#[no_mangle]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    // Explorer keeps the DLL for its lifetime; never ask to unload.
    S_FALSE
}
