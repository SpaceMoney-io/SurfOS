// SPDX-License-Identifier: Apache-2.0

#![cfg_attr(not(windows), forbid(unsafe_code))]

fn main() {
    #[cfg(windows)]
    {
        windows::run();
    }
    #[cfg(not(windows))]
    {
        eprintln!(
            "{}. On this system the same checks run as `surfos-installer`.",
            surfos_installer::PRODUCT
        );
        std::process::exit(2);
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::OsStr;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::sync::Mutex;

    use surfos_installer::{
        warning_view, BackupChoice, Mode, Session, ERASE_PHRASE, ERASE_WARNING,
    };
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, SetBkColor, SetTextColor};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetWindowTextLengthW, GetWindowTextW, MessageBoxW, PostQuitMessage, RegisterClassExW,
        SendMessageW, SetWindowTextW, ShowWindow, TranslateMessage, BS_AUTOCHECKBOX,
        BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, ES_AUTOHSCROLL,
        MB_ICONWARNING, MB_OK, MSG, SW_SHOW, WM_COMMAND, WM_CREATE, WM_CTLCOLORSTATIC, WM_DESTROY,
        WNDCLASSEXW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE,
    };

    const IDC_PHRASE: i32 = 1002;
    const IDC_CONFIRM: i32 = 1003;
    const IDC_CANCEL: i32 = 1004;
    const IDC_DRY: i32 = 1005;
    const COLOR_WARNING: COLORREF = 0x000000c0;
    const BM_GETCHECK: u32 = 0x00F0;
    const BM_SETCHECK: u32 = 0x00F1;

    struct Window {
        session: Session,
        warning: isize,
        phrase: isize,
        confirm: isize,
        cancel: isize,
        dry: isize,
    }

    static STATE: Mutex<Option<Window>> = Mutex::new(None);

    pub fn run() {
        let class_name = wide("SurfOSInstaller");
        let title = wide("SurfOS Installer");
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            if RegisterClassExW(&class) == 0 {
                return;
            }
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                760,
                520,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            ShowWindow(hwnd, SW_SHOW);
            let mut message = MSG {
                hwnd: std::ptr::null_mut(),
                message: 0,
                wParam: 0,
                lParam: 0,
                time: 0,
                pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
            };
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_CREATE => {
                create_controls(hwnd);
                0
            }
            WM_COMMAND => {
                on_command(hwnd, (wparam & 0xffff) as i32);
                0
            }
            WM_CTLCOLORSTATIC => {
                let warning = STATE
                    .lock()
                    .ok()
                    .and_then(|state| state.as_ref().map(|window| window.warning));
                if warning == Some(lparam) {
                    SetTextColor(wparam as _, COLOR_WARNING);
                    SetBkColor(wparam as _, 0x00ffffff);
                    return CreateSolidBrush(0x00ffffff) as LRESULT;
                }
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }

    unsafe fn create_controls(parent: HWND) {
        let instance = GetModuleHandleW(std::ptr::null());
        let warning = handle(control(
            parent,
            instance,
            "STATIC",
            ERASE_WARNING,
            WS_CHILD | WS_VISIBLE,
            16,
            16,
            720,
            220,
            1001,
        ));
        let dry = control(
            parent,
            instance,
            "BUTTON",
            "Dry-run (do not write the disk)",
            WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX as u32,
            16,
            250,
            360,
            28,
            IDC_DRY,
        );
        let _ = SendMessageW(dry, BM_SETCHECK, 1, 0);
        let phrase = control(
            parent,
            instance,
            "EDIT",
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            16,
            300,
            360,
            28,
            IDC_PHRASE,
        );
        let confirm = control(
            parent,
            instance,
            "BUTTON",
            "Erase the drive and stage the installer",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            16,
            350,
            420,
            36,
            IDC_CONFIRM,
        );
        let cancel = control(
            parent,
            instance,
            "BUTTON",
            "Cancel",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
            450,
            350,
            160,
            36,
            IDC_CANCEL,
        );
        EnableWindow(confirm, 0);
        if let Ok(mut state) = STATE.lock() {
            *state = Some(Window {
                session: prepared_session(Mode::DryRun),
                warning,
                phrase: handle(phrase),
                confirm: handle(confirm),
                cancel: handle(cancel),
                dry: handle(dry),
            });
        }
    }

    fn prepared_session(mode: Mode) -> Session {
        let mut session = Session::new(mode);
        let machine = surfos_installer::machine::collect_windows();
        if let Some(disk) = machine.disks.iter().find(|disk| {
            surfos_installer::is_whole_disk(&disk.id)
                && disk.size_bytes >= surfos_installer::machine::MIN_DISK_BYTES
        }) {
            session.targets = vec![disk.id.clone()];
            session.serials = vec![disk.serial.clone()];
        }
        session.machine = Some(machine);
        session.backup = BackupChoice::Skip;
        session.bitlocker_acked = true;
        if let (Ok(manifest), Ok(image), Ok(key)) = (
            std::env::var("SURFOS_IMAGE_MANIFEST"),
            std::env::var("SURFOS_IMAGE_FILE"),
            std::env::var("SURFOS_IMAGE_KEY"),
        ) {
            session.image_verified = surfos_installer::image::verify_paths(
                std::path::Path::new(&manifest),
                std::path::Path::new(&image),
                std::path::Path::new(&key),
            )
            .is_ok();
        }
        session
    }

    unsafe fn on_command(hwnd: HWND, id: i32) {
        let Ok(mut guard) = STATE.lock() else {
            return;
        };
        let Some(window) = guard.as_mut() else {
            return;
        };
        match id {
            IDC_CANCEL => {
                let _ = window.cancel;
                window.session.cancel();
                message(hwnd, "Cancelled. Nothing was written.");
                DestroyWindow(hwnd);
            }
            IDC_PHRASE | IDC_DRY | IDC_CONFIRM => {
                let phrase = window_text(as_hwnd(window.phrase));
                let dry = SendMessageW(as_hwnd(window.dry), BM_GETCHECK, 0, 0) == 1;
                window.session.mode = if dry { Mode::DryRun } else { Mode::Execute };
                window.session.phrase = phrase;
                let view = warning_view(&window.session);
                let enabled = view
                    .iter()
                    .find(|control| control.id == "confirm")
                    .map(|control| control.enabled)
                    .unwrap_or(false);
                EnableWindow(as_hwnd(window.confirm), i32::from(enabled));
                if let Some(label) = view
                    .iter()
                    .find(|control| control.id == "confirm")
                    .map(|control| control.text.clone())
                {
                    let wide_label = wide(&label);
                    SetWindowTextW(as_hwnd(window.confirm), wide_label.as_ptr());
                }
                if id == IDC_CONFIRM && enabled && window.session.phrase.trim() == ERASE_PHRASE {
                    match window.session.authorize() {
                        Ok(auth) if auth.dry_run() => {
                            message(hwnd, "Dry-run only. The disk was not written.");
                        }
                        Ok(auth) => {
                            std::env::set_var("SURFOS_INSTALL_EXECUTE", "1");
                            if surfos_installer::LiveDisk::open(&auth).is_ok() {
                                message(
                                    hwnd,
                                    "Confirmed. The disk is not wiped in this window. Staging continues only after this confirmation, and Cancel before it writes nothing.",
                                );
                            }
                        }
                        Err(err) => message(hwnd, &err.to_string()),
                    }
                }
            }
            _ => {}
        }
    }

    unsafe fn control(
        parent: HWND,
        instance: windows_sys::Win32::Foundation::HINSTANCE,
        class_name: &str,
        text: &str,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        id: i32,
    ) -> HWND {
        let class_name = wide(class_name);
        let text = wide(text);
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            text.as_ptr(),
            style,
            x,
            y,
            w,
            h,
            parent,
            id as _,
            instance,
            std::ptr::null(),
        )
    }

    fn handle(hwnd: HWND) -> isize {
        hwnd as isize
    }

    fn as_hwnd(value: isize) -> HWND {
        value as HWND
    }

    unsafe fn window_text(hwnd: HWND) -> String {
        let length = GetWindowTextLengthW(hwnd);
        let mut buf = vec![0u16; (length + 1) as usize];
        GetWindowTextW(hwnd, buf.as_mut_ptr(), length + 1);
        let end = buf.iter().position(|unit| *unit == 0).unwrap_or(buf.len());
        std::ffi::OsString::from_wide(&buf[..end])
            .to_string_lossy()
            .into_owned()
    }

    unsafe fn message(hwnd: HWND, text: &str) {
        let text = wide(text);
        let title = wide("SurfOS Installer");
        MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
    }

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
}
