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

pub fn keep_running_marker() -> io::Result<OwnedHandle> {
    // Match AppMutex in installer/scta.iss. Inno checks for the named object's
    // existence, so holding its handle suffices without acquiring the mutex.
    let mutex = unsafe { CreateMutexW(null(), 0, w!("Local\\SCTA.Running")) };
    if mutex.is_null() {
        return Err(io::Error::last_os_error());
    }
    // CreateMutexW returned a live handle our process owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(mutex) })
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
