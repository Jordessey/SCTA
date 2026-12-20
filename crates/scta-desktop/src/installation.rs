use std::{
    io,
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::null,
};
use windows_sys::{Win32::System::Threading::CreateMutexW, w};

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
