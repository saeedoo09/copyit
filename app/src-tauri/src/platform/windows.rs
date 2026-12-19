use crate::i18n::{self, Lang};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

const NO_WINDOW: u32 = 0x0800_0000; // CREATE_NO_WINDOW

fn exe() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "copyit.exe".into())
}

pub fn system_lang_is_arabic() -> bool {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    // The primary language is the low 10 bits; LANG_ARABIC is 0x01.
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x01 }
}

/// Files on the clipboard (from Ctrl+C or Ctrl+X in Explorer), and whether
/// they were cut.
pub fn clipboard_files() -> Option<(Vec<PathBuf>, bool)> {
    use clipboard_win::{formats, get_clipboard, register_format};
    let files: Vec<String> = get_clipboard(formats::FileList).ok()?;
    if files.is_empty() {
        return None;
    }
    // Explorer marks a cut with "Preferred DropEffect" = DROPEFFECT_MOVE (2).
    let cut = register_format("Preferred DropEffect")
        .and_then(|f| get_clipboard::<Vec<u8>, _>(formats::RawData(f.get())).ok())
        .map(|b| b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) & 2 != 0)
        .unwrap_or(false);
    Some((files.into_iter().map(PathBuf::from).collect(), cut))
}

/// (key under HKCU\Software\Classes, verb, label picker, arguments)
fn menu_entries(lang: Lang) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let m = i18n::menu(lang);
    vec![
        (
            r"Directory\Background\shell",
            "copyIT.paste",
            m.paste,
            r#"paste "%V""#,
        ),
        (
            r"Directory\Background\shell",
            "copyIT.move",
            m.move_here,
            r#"paste --move "%V""#,
        ),
        (r"Directory\shell", "copyIT.paste", m.paste, r#"paste "%1""#),
        (
            r"Directory\shell",
            "copyIT.move",
            m.move_here,
            r#"paste --move "%1""#,
        ),
        (r"Drive\shell", "copyIT.paste", m.paste, r#"paste "%1""#),
        (
            r"Drive\shell",
            "copyIT.move",
            m.move_here,
            r#"paste --move "%1""#,
        ),
        (r"*\shell", "copyIT.copyto", m.copy_to, r#"copy-to "%1""#),
        (r"*\shell", "copyIT.moveto", m.move_to, r#"move-to "%1""#),
        (
            r"Directory\shell",
            "copyIT.copyto",
            m.copy_to,
            r#"copy-to "%1""#,
        ),
        (
            r"Directory\shell",
            "copyIT.moveto",
            m.move_to,
            r#"move-to "%1""#,
        ),
    ]
}

/// Adds or removes copyIT's entries in Explorer's right-click menu, for this
/// user only. On Windows 11 they appear under "Show more options" unless the
/// signed shell extension is installed.
pub fn set_context_menu(on: bool, lang: Lang) -> std::io::Result<()> {
    let classes = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(r"Software\Classes", KEY_ALL_ACCESS)?;
    let exe = exe();
    for (base, verb, label, args) in menu_entries(lang) {
        let path = format!(r"{base}\{verb}");
        let _ = classes.delete_subkey_all(&path);
        if !on {
            continue;
        }
        let (key, _) = classes.create_subkey(&path)?;
        key.set_value("MUIVerb", &label)?;
        key.set_value("Icon", &format!("\"{exe}\",0"))?;
        if verb.ends_with("to") {
            // One program start for many selected files: Explorer runs us
            // once per file, and copyIT merges them into one window.
            key.set_value("MultiSelectModel", &"Player")?;
        }
        let (cmd, _) = key.create_subkey("command")?;
        cmd.set_value("", &format!("\"{exe}\" {args}"))?;
    }
    Ok(())
}

fn hex(c: &[u8]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// The Windows accent color as (for light theme, for dark theme), the way
/// Windows 11 apps use it: a darker shade on light, a lighter one on dark.
pub fn accent() -> Option<(String, String)> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent")
        .ok()?;
    let palette = key.get_raw_value("AccentPalette").ok()?.bytes;
    if palette.len() < 32 {
        return None;
    }
    // Eight RGBA colors: Light3, Light2, Light1, Accent, Dark1, Dark2, Dark3, …
    // The base Accent entry matches the app's logo; the derived shades are
    // hue-shifted and were visibly off.
    let base = hex(&palette[12..16]);
    Some((base.clone(), base))
}

/// Keeps the computer from sleeping while this thread runs a job. The state
/// belongs to the calling thread and ends with it.
pub fn keep_awake(on: bool) {
    use windows::Win32::System::Power::*;
    let flags = if on {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe {
        SetThreadExecutionState(flags);
    }
}

/// Windows' own sounds: the notification sound when all went well, the
/// warning sound when files failed.
pub fn play_sound(ok: bool) {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let kind = if ok {
        MB_ICONASTERISK
    } else {
        MB_ICONEXCLAMATION
    };
    unsafe {
        let _ = MessageBeep(kind);
    }
}

/// Starts a shutdown in 60 seconds, or cancels a pending one.
pub fn shutdown(start: bool) -> Result<(), String> {
    let args: &[&str] = if start { &["/s", "/t", "60"] } else { &["/a"] };
    Command::new("shutdown")
        .args(args)
        .creation_flags(NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not run shutdown {}: {e}", args.join(" ")))
}

const RUN_ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";

/// While copying, copyIT asks Windows to start it once at the next sign-in,
/// so an interrupted job can be resumed. Removed when no job is running.
pub fn set_run_once(on: bool) {
    let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_ONCE) else {
        return;
    };
    if on {
        let _ = key.set_value("copyIT", &format!("\"{}\" --resume", exe()));
    } else {
        let _ = key.delete_value("copyIT");
    }
}

pub fn is_win11() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
        .ok()
        .and_then(|b| b.parse::<u32>().ok())
        .is_some_and(|b| b >= 22000)
}

pub fn open_folder(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

/// The menu on copyIT's taskbar icon: New copy, History, Settings.
pub fn set_jump_list(lang: Lang) {
    let labels = i18n::jump(lang);
    let tasks = [
        (labels[0], "new"),
        (labels[1], "history"),
        (labels[2], "settings"),
    ];
    // COM needs its own thread here: Tauri's main thread already chose how
    // it uses COM, and this must not disturb it.
    let spawned = std::thread::Builder::new()
        .name("jump-list".into())
        .spawn(move || {
            if let Err(e) = unsafe { jump_list(&tasks) } {
                eprintln!("could not set the taskbar jump list: {e}");
            }
        });
    if let Err(e) = spawned {
        eprintln!("could not start the jump-list thread: {e}");
    }
}

unsafe fn jump_list(tasks: &[(&str, &str)]) -> windows::core::Result<()> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
    use windows::Win32::System::Com::StructuredStorage::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::Common::*;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::*;

    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let result = (|| -> windows::core::Result<()> {
        let exe = HSTRING::from(exe());
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let mut slots = 0u32;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        let items: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for (title, arg) in tasks {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&exe)?;
            link.SetArguments(&HSTRING::from(*arg))?;
            link.SetIconLocation(&exe, 0)?;
            let store: IPropertyStore = link.cast()?;
            let value = PROPVARIANT::from(*title);
            store.SetValue(&PKEY_Title, &value)?;
            store.Commit()?;
            items.AddObject(&link)?;
        }
        let array: IObjectArray = items.cast()?;
        list.AddUserTasks(&array)?;
        list.CommitList()?;
        Ok(())
    })();
    CoUninitialize();
    result
}
