//! Keep the Windows message loop and telemetry running while the window is hidden.
use anyhow::{Context, Result, bail, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    mem::size_of,
    ptr::{null, without_provenance},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                DefSubclassProc, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
                NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW, RemoveWindowSubclass, SetWindowSubclass,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, DestroyMenu, FindWindowW,
                GetCursorPos, GetPropW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
                LoadIconW, MF_STRING, PostMessageW, RegisterWindowMessageW, RemovePropW,
                SIZE_MINIMIZED, SW_HIDE, SW_RESTORE, SetForegroundWindow, SetPropW, ShowWindow,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CLOSE, WM_LBUTTONUP,
                WM_NCDESTROY, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_SIZE,
            },
        },
    },
    w,
};

const MINIMIZE_TO_TRAY: u32 = WM_APP + 0x53;
const TRAY_ICON_EVENT: u32 = WM_APP + 0x54;
const ACTIVATE: u32 = WM_APP + 0x55;
const WINDOW_PROPERTY: windows_sys::core::PCWSTR = w!("SCTA.PrimaryWindow.v1");
const TRAY_ICON_ID: u32 = 1;
const APP_ICON_RESOURCE: usize = 1;
const SUBCLASS_ID: usize = 1;
const SHOW_COMMAND: usize = 1;
const EXIT_COMMAND: usize = 2;

pub fn activate_existing() -> bool {
    unsafe {
        let hwnd = FindWindowW(null(), w!("Star Citizen Telemetry Agent"));
        if hwnd.is_null() || GetPropW(hwnd, WINDOW_PROPERTY).is_null() {
            return false;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 {
            return false;
        }
        // The launcher can pass its foreground permission to the existing window.
        AllowSetForegroundWindow(pid);
        PostMessageW(hwnd, ACTIVATE, 0, 0) != 0
    }
}

pub fn install(cc: &eframe::CreationContext<'_>) -> Result<()> {
    let handle = cc.window_handle().context("Window handle unavailable")?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        bail!("Expected a Windows window");
    };
    let hwnd = win32.hwnd.get() as HWND;
    // Eframe creates this window and calls us on its owning thread.
    let installed = unsafe {
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        SetWindowSubclass(
            hwnd,
            Some(window_proc),
            SUBCLASS_ID,
            taskbar_created as usize,
        )
    };
    ensure!(installed != 0, "Could not install the SCTA tray handler");
    if unsafe { SetPropW(hwnd, WINDOW_PROPERTY, without_provenance(1)) } == 0 {
        return Err(std::io::Error::last_os_error()).context("Could not mark the SCTA window");
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    taskbar_created: usize,
) -> LRESULT {
    // Windows invokes the subclass on the owning GUI thread with a live HWND.
    unsafe {
        match message {
            WM_SIZE if wparam == SIZE_MINIMIZED as usize => {
                // Wait until the default window procedure has processed the minimize.
                PostMessageW(hwnd, MINIMIZE_TO_TRAY, 0, 0);
            }
            MINIMIZE_TO_TRAY => {
                if IsIconic(hwnd) != 0 && IsWindowVisible(hwnd) != 0 && notify(hwnd, NIM_ADD) {
                    ShowWindow(hwnd, SW_HIDE);
                }
                return 0;
            }
            TRAY_ICON_EVENT if wparam == TRAY_ICON_ID as usize => {
                match lparam as u32 {
                    WM_LBUTTONUP => restore(hwnd),
                    WM_RBUTTONUP => show_menu(hwnd),
                    _ => {}
                }
                return 0;
            }
            ACTIVATE => {
                if IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
                    restore(hwnd);
                } else {
                    SetForegroundWindow(hwnd);
                }
                return 0;
            }
            WM_NCDESTROY => {
                RemovePropW(hwnd, WINDOW_PROPERTY);
                notify(hwnd, NIM_DELETE);
                RemoveWindowSubclass(hwnd, Some(window_proc), subclass_id);
            }
            message
                if message as usize == taskbar_created
                    && taskbar_created != 0
                    && IsIconic(hwnd) != 0
                    && IsWindowVisible(hwnd) == 0
                    && !notify(hwnd, NIM_ADD) =>
            {
                restore(hwnd);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

unsafe fn notify(hwnd: HWND, operation: NOTIFY_ICON_MESSAGE) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    // The icon is a shared resource embedded in scta-desktop.exe.
    unsafe {
        if operation == NIM_ADD {
            // Win32 accepts the integer resource ID in the low word of this argument.
            data.hIcon = LoadIconW(
                GetModuleHandleW(null()),
                without_provenance(APP_ICON_RESOURCE),
            );
            if data.hIcon.is_null() {
                return false;
            }
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            data.uCallbackMessage = TRAY_ICON_EVENT;
            let mut tooltip = [0; 128];
            for (slot, unit) in tooltip.iter_mut().zip("SCTA".encode_utf16()) {
                *slot = unit;
            }
            data.szTip = tooltip;
        }
        Shell_NotifyIconW(operation, &data) != 0
    }
}

unsafe fn restore(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
        notify(hwnd, NIM_DELETE);
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let mut cursor = POINT::default();
        if GetCursorPos(&mut cursor) == 0 {
            return;
        }
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, SHOW_COMMAND, w!("Open SCTA"));
        AppendMenuW(menu, MF_STRING, EXIT_COMMAND, w!("Exit SCTA"));
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        // Let the Shell dismiss the menu before handling the selected command.
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match command as usize {
            SHOW_COMMAND => restore(hwnd),
            EXIT_COMMAND => post_tray_exit(hwnd),
            _ => {}
        }
    }
}

fn post_tray_exit(hwnd: HWND) {
    // Eframe consumes the close request on its next frame. Windows doesn't
    // generate a redraw for a hidden window, so explicitly queue the paint
    // message that winit translates into RedrawRequested.
    unsafe {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
        PostMessageW(hwnd, WM_PAINT, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, MSG, PM_REMOVE, PeekMessageW, SendMessageW, WS_POPUP,
    };

    fn hidden_window() -> HWND {
        // Each test owns its window and leaves the real tray alone.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                w!("SCTA tray test"),
                WS_POPUP,
                0,
                0,
                100,
                100,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!hwnd.is_null());
        hwnd
    }

    #[test]
    fn windows_minimize_defers_the_tray_transition() {
        let hwnd = hidden_window();
        unsafe {
            let installed = SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID, 0);
            SendMessageW(hwnd, WM_SIZE, SIZE_MINIMIZED as usize, 0);
            let mut msg = MSG::default();
            let queued = PeekMessageW(
                &mut msg,
                hwnd,
                MINIMIZE_TO_TRAY,
                MINIMIZE_TO_TRAY,
                PM_REMOVE,
            );
            DestroyWindow(hwnd);
            assert_ne!(installed, 0);
            assert_ne!(queued, 0);
        }
    }

    #[test]
    fn activation_restores_a_hidden_window() {
        let hwnd = hidden_window();
        unsafe {
            assert_ne!(
                SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID, 0),
                0
            );
            SendMessageW(hwnd, ACTIVATE, 0, 0);
            let visible = IsWindowVisible(hwnd);
            DestroyWindow(hwnd);
            assert_ne!(visible, 0);
        }
    }

    #[test]
    fn tray_exit_queues_close_then_redraw_without_restoring_the_window() {
        let hwnd = hidden_window();
        post_tray_exit(hwnd);

        let mut messages = Vec::new();
        let visible = unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, hwnd, WM_PAINT, WM_CLOSE, PM_REMOVE) != 0 {
                messages.push(msg.message);
            }
            let visible = IsWindowVisible(hwnd);
            DestroyWindow(hwnd);
            visible
        };
        assert_eq!(visible, 0);
        assert_eq!(messages, [WM_CLOSE, WM_PAINT]);
    }
}
