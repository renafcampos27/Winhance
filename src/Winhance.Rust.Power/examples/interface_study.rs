#![windows_subsystem = "windows"]
// Isolated UI experiment. No calls to Winhance settings or application management.
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn populate(list: HWND, filter: &str) {
    unsafe {
        SendMessageW(list, WM_SETREDRAW, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for i in 1..=300 {
            let item = format!("Aplicação {i:03}");
            if item.contains(filter) {
                SendMessageW(list, LB_ADDSTRING, 0, wide(&item).as_ptr() as isize);
            }
        }
        SendMessageW(list, WM_SETREDRAW, 1, 0);
        InvalidateRect(list, null(), 1);
        UpdateWindow(list);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        match m {
            WM_COMMAND if (wp >> 16) == EN_CHANGE as usize && wp & 65535 == 1 => {
                let mut text = [0; 256];
                let len = GetWindowTextW(lp as HWND, text.as_mut_ptr(), 256);
                populate(
                    GetDlgItem(h, 2),
                    &String::from_utf16_lossy(&text[..len as usize]),
                );
                0
            }
            WM_TIMER | WM_CLOSE => {
                DestroyWindow(h);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}
fn main() {
    let Some(log) = std::env::var_os("STUDY_LOG") else {
        return;
    };
    unsafe {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
        }
        SetProcessDpiAwarenessContext(-4);
        let inst = GetModuleHandleW(null());
        let class = w!("WinhanceInterfaceStudy");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst,
            lpszClassName: class,
            hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(
            0,
            class,
            w!("Winhance · Rust"),
            WS_OVERLAPPEDWINDOW,
            -6000,
            -4000,
            800,
            600,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        assert!(!h.is_null());
        let base = WS_CHILD | WS_VISIBLE;
        let child = |kind, label, style, y, height, id: usize| {
            let c = CreateWindowExW(
                0,
                kind,
                label,
                style,
                16,
                y,
                740,
                height,
                h,
                id as HMENU,
                inst,
                null(),
            );
            assert!(!c.is_null());
            SendMessageW(c, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 0);
            c
        };
        child(w!("STATIC"), w!("&Procurar"), base, 12, 22, 10);
        let edit = child(
            w!("EDIT"),
            w!(""),
            base | WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            36,
            32,
            1,
        );
        child(w!("STATIC"), w!("&Aplicações"), base, 76, 22, 11);
        let list = child(
            w!("LISTBOX"),
            w!(""),
            base | WS_TABSTOP | WS_BORDER | WS_VSCROLL | LBS_NOTIFY as u32,
            100,
            430,
            2,
        );
        populate(list, "");
        ShowWindow(h, SW_SHOWNOACTIVATE);
        if IsWindowVisible(h) == 0 {
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        assert_ne!(IsWindowVisible(h), 0);
        UpdateWindow(h);
        assert_eq!(SendMessageW(list, LB_GETCOUNT, 0, 0), 300);
        SetWindowTextW(edit, w!("012"));
        assert_eq!(SendMessageW(list, LB_GETCOUNT, 0, 0), 1);
        assert_eq!(SendMessageW(list, LB_SETCURSEL, 0, 0), 0);
        let mut item = [0u16; 64];
        let n = SendMessageW(list, LB_GETTEXT, 0, item.as_mut_ptr() as isize);
        assert_eq!(
            String::from_utf16_lossy(&item[..n as usize]),
            "Aplicação 012"
        );
        SetWindowTextW(edit, w!(""));
        assert_eq!(SendMessageW(list, LB_GETCOUNT, 0, 0), 300);
        UpdateWindow(h);
        std::fs::write(log, format!("ready {}", h as usize)).unwrap();
        SetTimer(h, 1, 3200, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
