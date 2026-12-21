use std::{
    fs, io,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    w,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_64KEY},
};

pub fn is_installed() -> bool {
    let installed_application = || -> io::Result<bool> {
        // Inno Setup registers the per-user installation under its stable AppId.
        let record = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{E4BBCE55-7DA8-4E3F-9B52-DD231193AD89}_is1",
            KEY_READ | KEY_WOW64_64KEY,
        )?;
        let directory = PathBuf::from(record.get_value::<String, _>("InstallLocation")?);
        let installed_exe = fs::canonicalize(directory.join("scta-desktop.exe"))?;
        let current_exe = fs::canonicalize(std::env::current_exe()?)?;
        Ok(installed_exe == current_exe)
    };
    installed_application().unwrap_or(false)
}

pub fn claim_instance() -> io::Result<Option<OwnedHandle>> {
    // Match AppMutex in installer/scta.iss. The handle keeps the marker alive.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let (mutex, last_error) = unsafe {
            let mutex = CreateMutexW(null(), 0, w!("Local\\SCTA.Running"));
            (mutex, GetLastError())
        };
        if mutex.is_null() {
            return Err(io::Error::from_raw_os_error(last_error as i32));
        }
        let marker = unsafe { OwnedHandle::from_raw_handle(mutex) };
        if last_error != ERROR_ALREADY_EXISTS {
            return Ok(Some(marker));
        }
        // Drop our handle before retrying so a closing first instance can
        // release the marker. The first instance may still be creating its UI.
        drop(marker);
        if crate::tray::activate_existing() {
            return Ok(None);
        }
        if std::time::Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "SCTA is already running, but its window did not become available",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

pub fn open_download_folder(path: &Path) -> anyhow::Result<()> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // Ask Windows to open the directory. The installer is opened by the user
    // through Explorer with the download's Internet zone marker intact.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            path.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    anyhow::ensure!(
        result > 32,
        "Could not open the download folder (Windows error {result})"
    );
    Ok(())
}
