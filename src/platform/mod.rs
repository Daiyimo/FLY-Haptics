use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use tokio::sync::watch;
use windows::Win32::Foundation::{
    COLORREF, CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE,
    HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CLIP_DEFAULT_PRECIS, COLOR_MENU, COLOR_MENUTEXT, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, FW_NORMAL, FW_SEMIBOLD, FillRect, GetMonitorInfoW, GetSysColor,
    GetSysColorBrush, HBRUSH, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    OUT_TT_PRECIS, PS_SOLID, RestoreDC, RoundRect, SaveDC, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_MODE, OPEN_ALWAYS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
    RRF_RT_REG_SZ, RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETFOCUS, NIM_SETVERSION,
    NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    Shell_NotifyIconGetRect, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW, DI_NORMAL, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, DrawIconEx, GWLP_USERDATA, GetCursorPos,
    GetWindowLongPtrW, HICON, HMENU, IDC_ARROW, LoadCursorW, LoadIconW, MB_ICONERROR,
    MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MESSAGEBOX_STYLE, MF_DISABLED, MF_OWNERDRAW,
    MF_SEPARATOR, MSG, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SW_HIDE, SW_SHOWNORMAL, SetForegroundWindow, SetProcessDPIAware,
    SetWindowLongPtrW, ShowWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY,
    WM_DRAWITEM, WM_LBUTTONDBLCLK, WM_MEASUREITEM, WM_NULL, WM_QUIT, WM_RBUTTONUP, WNDCLASSW,
    WS_OVERLAPPED,
};
use windows::core::PCWSTR;

const TRAY_CALLBACK: u32 = 0x8001;
const TRAY_ICON_ID: u32 = 1;
const TRAY_MENU_TITLE: &str = "FLY-Haptics";
const MENU_HEADER: usize = 3;
const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;
const NIN_KEYSELECT: u32 = 0x0401;
const STARTUP_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn hidhide_installed() -> Option<bool> {
    let service = wide("SYSTEM\\CurrentControlSet\\Services\\HidHide");
    let mut key = HKEY::default();
    let result = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(service.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    match result {
        ERROR_SUCCESS => {
            let _ = unsafe { RegCloseKey(key) };
            Some(true)
        }
        ERROR_FILE_NOT_FOUND => Some(false),
        _ => None,
    }
}

pub fn starts_at_login() -> io::Result<bool> {
    let mut size = 0;
    let key = wide(STARTUP_KEY);
    let name = wide(crate::models::APP_NAME);
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    match result {
        ERROR_SUCCESS => Ok(size > 2),
        ERROR_FILE_NOT_FOUND => Ok(false),
        error => Err(io::Error::from_raw_os_error(error.0 as i32)),
    }
}

pub fn set_starts_at_login(enabled: bool) -> io::Result<()> {
    let data = if enabled {
        let exe = std::env::current_exe()?;
        Some(
            wide(&format!("\"{}\" --startup", exe.display()))
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let mut run = HKEY::default();
    let key = wide(STARTUP_KEY);
    let name = wide(crate::models::APP_NAME);
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut run,
        )
    };
    if opened != ERROR_SUCCESS {
        if !enabled && opened == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        return Err(io::Error::from_raw_os_error(opened.0 as i32));
    }
    let result = unsafe {
        let result = match data {
            Some(data) => RegSetValueExW(run, PCWSTR(name.as_ptr()), None, REG_SZ, Some(&data)),
            None => RegDeleteValueW(run, PCWSTR(name.as_ptr())),
        };
        let _ = RegCloseKey(run);
        result
    };
    if result == ERROR_SUCCESS || (!enabled && result == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result.0 as i32))
    }
}

pub fn wide(text: &str) -> Vec<u16> {
    let mut value: Vec<u16> = text.encode_utf16().collect();
    value.push(0);
    value
}

pub fn enable_dpi_awareness() {
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_err() {
            let _ = SetProcessDPIAware();
        }
    }
}

pub fn open_browser(url: &str) -> io::Result<()> {
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(wide("open").as_ptr()),
            PCWSTR(wide(url).as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0.is_null() || result.0 as isize <= 32 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn show_launch_error(message: &str) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
            None,
            PCWSTR(wide(message).as_ptr()),
            PCWSTR(wide("FLY-Haptics").as_ptr()),
            MESSAGEBOX_STYLE(MB_OK.0 | MB_ICONERROR.0),
        );
    }
}

pub fn run_ds_test_window() {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
            None,
            PCWSTR(wide("请让此窗口保持前台几秒，待 Fusion 识别测试会话。使用 Alt+Tab 返回浏览器，在「DS 兼容测试」中按一下手柄。\n\n测试完成后，可关闭此窗口或点击网页里的「结束测试」。").as_ptr()),
            PCWSTR(wide("FLY-Haptics · DS 兼容测试会话").as_ptr()),
            MESSAGEBOX_STYLE(MB_OK.0 | MB_ICONINFORMATION.0 | MB_SETFOREGROUND.0),
        );
    }
}

pub fn hide_window(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000);
}

pub struct DataLock {
    handle: HANDLE,
}

impl DataLock {
    pub fn new(path: &Path) -> io::Result<Self> {
        let value = wide(&path.to_string_lossy());
        let handle = unsafe {
            CreateFileW(
                PCWSTR(value.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        match handle {
            Ok(handle) => Ok(Self { handle }),
            Err(error) => Err(io::Error::other(error.to_string())),
        }
    }
}

// HANDLE is process-wide and remains valid while the lock is held.
unsafe impl Send for DataLock {}

impl Drop for DataLock {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

struct TrayContext {
    page: String,
    quit: watch::Sender<()>,
    notify: NOTIFYICONDATAW,
    taskbar_created: u32,
    modern_callbacks: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum TrayAction {
    None,
    Open,
    Menu,
}

fn tray_action(lparam: LPARAM, modern: bool) -> TrayAction {
    let packed = lparam.0 as u32;
    let event = if modern {
        if packed >> 16 != TRAY_ICON_ID {
            return TrayAction::None;
        }
        packed & 0xffff
    } else {
        packed
    };
    match (modern, event) {
        (true, NIN_SELECT | NIN_KEYSELECT) | (false, WM_LBUTTONDBLCLK) => TrayAction::Open,
        (true, WM_CONTEXTMENU) | (false, WM_RBUTTONUP) => TrayAction::Menu,
        _ => TrayAction::None,
    }
}

pub fn run_tray(page: String, quit: watch::Sender<()>, stop: Arc<AtomicBool>) {
    thread::spawn(move || {
        let _ = tray_loop(page, quit, stop);
    });
}

fn tray_loop(page: String, quit: watch::Sender<()>, stop: Arc<AtomicBool>) -> io::Result<()> {
    unsafe {
        let instance = GetModuleHandleW(PCWSTR(std::ptr::null())).unwrap_or_default();
        let instance = HINSTANCE(instance.0);
        // Win32 accepts the icon's numeric resource ID in place of a string pointer.
        let icon = LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))
            .or_else(|_| LoadIconW(None, PCWSTR(32512 as *const u16)))
            .unwrap_or_default();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let mut notify = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TRAY_CALLBACK,
            hIcon: icon,
            ..Default::default()
        };
        let tip = wide(TRAY_MENU_TITLE);
        notify.szTip[..tip.len()].copy_from_slice(&tip);
        let mut context = TrayContext {
            page,
            quit,
            notify,
            taskbar_created: RegisterWindowMessageW(PCWSTR(wide("TaskbarCreated").as_ptr())),
            modern_callbacks: false,
        };
        let class_name = wide("FLY-HapticsTray");
        let window_class = WNDCLASSW {
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hInstance: instance,
            lpfnWndProc: Some(tray_window_proc),
            hIcon: icon,
            hCursor: cursor,
            hbrBackground: HBRUSH::default(),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&window_class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let window = match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            None,
            WS_OVERLAPPED,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        ) {
            Ok(window) => window,
            Err(error) => {
                return Err(io::Error::other(error.to_string()));
            }
        };
        if window.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        context.notify.hWnd = window;
        let context = &raw mut context;
        SetWindowLongPtrW(window, GWLP_USERDATA, context as isize);
        (*context).modern_callbacks = register_tray_icon((*context).notify);
        let _ = ShowWindow(window, SW_HIDE);
        let mut message: MSG = std::mem::zeroed();
        loop {
            if stop.load(Ordering::Relaxed) {
                let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            let peeked = PeekMessageW(&mut message, None, 0, 0, PM_REMOVE);
            if peeked.0 == 0 {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            let _ = TranslateMessage(&message);
            let _ = DispatchMessageW(&message);
            if message.message == WM_QUIT {
                break;
            }
        }
        Ok(())
    }
}

fn register_tray_icon(mut notify: NOTIFYICONDATAW) -> bool {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &notify);
        notify.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &notify).as_bool()
    }
}

unsafe extern "system" fn tray_window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let context = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut TrayContext;
        if context.is_null() {
            return DefWindowProcW(window, message, wparam, lparam);
        }
        match message {
            message if message != 0 && message == (*context).taskbar_created => {
                (*context).modern_callbacks = register_tray_icon((*context).notify);
                LRESULT(0)
            }
            TRAY_CALLBACK => match tray_action(lparam, (*context).modern_callbacks) {
                TrayAction::Open => {
                    let _ = open_browser(&(*context).page);
                    LRESULT(0)
                }
                TrayAction::Menu => {
                    let choice = show_tray_menu((*context).notify);
                    if choice == MENU_OPEN as i32 {
                        let _ = open_browser(&(*context).page);
                    } else if choice == MENU_QUIT as i32 {
                        let _ = (*context).quit.send(());
                        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    LRESULT(0)
                }
                TrayAction::None => DefWindowProcW(window, message, wparam, lparam),
            },
            WM_MEASUREITEM if wparam.0 == 0 && lparam.0 != 0 => {
                let measure = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
                if measure.CtlType != ODT_MENU {
                    return DefWindowProcW(window, message, wparam, lparam);
                }
                let scale = tray_scale(window);
                let row_height = match measure.itemID {
                    id if id == MENU_HEADER as u32 => 49,
                    0 => 9,
                    id if id == MENU_OPEN as u32 || id == MENU_QUIT as u32 => 37,
                    _ => return DefWindowProcW(window, message, wparam, lparam),
                };
                measure.itemWidth = scaled(238, scale) as u32;
                measure.itemHeight = scaled(row_height, scale) as u32;
                LRESULT(1)
            }
            WM_DRAWITEM if wparam.0 == 0 && lparam.0 != 0 => {
                let draw = &*(lparam.0 as *const DRAWITEMSTRUCT);
                if draw.CtlType != ODT_MENU {
                    return DefWindowProcW(window, message, wparam, lparam);
                }
                let scale = tray_scale(window);
                match draw.itemID {
                    id if id == MENU_HEADER as u32 => {
                        draw_tray_header(draw, (*context).notify.hIcon, scale)
                    }
                    0 => draw_tray_separator(draw, scale),
                    id if id == MENU_OPEN as u32 || id == MENU_QUIT as u32 => {
                        draw_tray_action(draw, scale)
                    }
                    _ => return DefWindowProcW(window, message, wparam, lparam),
                }
                LRESULT(1)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(window);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = Shell_NotifyIconW(NIM_DELETE, &(*context).notify);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

fn create_tray_menu() -> windows::core::Result<HMENU> {
    unsafe {
        let menu = CreatePopupMenu()?;
        let populated = (|| {
            AppendMenuW(
                menu,
                MF_OWNERDRAW | MF_DISABLED,
                MENU_HEADER,
                PCWSTR::null(),
            )?;
            AppendMenuW(menu, MF_OWNERDRAW | MF_SEPARATOR, 0, PCWSTR::null())?;
            AppendMenuW(
                menu,
                MF_OWNERDRAW,
                MENU_OPEN,
                PCWSTR(wide("打开配置页面").as_ptr()),
            )?;
            AppendMenuW(menu, MF_OWNERDRAW | MF_SEPARATOR, 0, PCWSTR::null())?;
            AppendMenuW(menu, MF_OWNERDRAW, MENU_QUIT, PCWSTR(wide("退出").as_ptr()))
        })();
        if let Err(error) = populated {
            let _ = DestroyMenu(menu);
            return Err(error);
        }
        Ok(menu)
    }
}

fn tray_scale(window: HWND) -> f32 {
    unsafe { GetDpiForWindow(window).max(96) as f32 / 96.0 }
}

fn scaled(value: i32, scale: f32) -> i32 {
    (value as f32 * scale).round() as i32
}

fn draw_menu_text(
    dc: HDC,
    text: &str,
    bounds: RECT,
    point_size: f32,
    weight: i32,
    color: COLORREF,
    scale: f32,
) {
    unsafe {
        let font = CreateFontW(
            -(point_size * scale).round() as i32,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            DEFAULT_PITCH.0 as u32,
            PCWSTR(wide("Segoe UI").as_ptr()),
        );
        if font.is_invalid() {
            return;
        }
        let previous = SelectObject(dc, font.into());
        let _ = SetBkMode(dc, TRANSPARENT);
        let _ = SetTextColor(dc, color);
        let mut line = bounds;
        DrawTextW(
            dc,
            &mut wide(text),
            &mut line,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
        );
        let _ = SelectObject(dc, previous);
        let _ = DeleteObject(font.into());
    }
}

fn draw_tray_header(draw: &DRAWITEMSTRUCT, icon: HICON, scale: f32) {
    unsafe {
        let dc = draw.hDC;
        let saved = SaveDC(dc);
        if saved == 0 {
            return;
        }
        let bounds = draw.rcItem;
        let _ = FillRect(dc, &bounds, GetSysColorBrush(COLOR_MENU));
        let _ = DrawIconEx(
            dc,
            bounds.left + scaled(10, scale),
            bounds.top + scaled(8, scale),
            icon,
            scaled(32, scale),
            scaled(32, scale),
            0,
            None,
            DI_NORMAL,
        );
        let left = bounds.left + scaled(51, scale);
        let right = bounds.right - scaled(10, scale);
        let ink = COLORREF(GetSysColor(COLOR_MENUTEXT));
        draw_menu_text(
            dc,
            TRAY_MENU_TITLE,
            RECT {
                left,
                right,
                top: bounds.top + scaled(5, scale),
                bottom: bounds.top + scaled(26, scale),
            },
            10.5,
            FW_SEMIBOLD.0 as i32,
            ink,
            scale,
        );
        draw_menu_text(
            dc,
            "本地配置服务",
            RECT {
                left,
                right,
                top: bounds.top + scaled(26, scale),
                bottom: bounds.top + scaled(44, scale),
            },
            9.0,
            FW_NORMAL.0 as i32,
            COLORREF(0x0069606a),
            scale,
        );
        let _ = RestoreDC(dc, saved);
    }
}

fn draw_tray_separator(draw: &DRAWITEMSTRUCT, scale: f32) {
    unsafe {
        let dc = draw.hDC;
        let bounds = draw.rcItem;
        let _ = FillRect(dc, &bounds, GetSysColorBrush(COLOR_MENU));
        let top = bounds.top + (bounds.bottom - bounds.top) / 2;
        let brush = CreateSolidBrush(COLORREF(0x00ebe6eb));
        let _ = FillRect(
            dc,
            &RECT {
                left: bounds.left + scaled(10, scale),
                right: bounds.right - scaled(10, scale),
                top,
                bottom: top + scaled(1, scale).max(1),
            },
            brush,
        );
        let _ = DeleteObject(brush.into());
    }
}

fn tray_action_label(item_id: u32) -> Option<&'static str> {
    match item_id {
        id if id == MENU_OPEN as u32 => Some("打开配置页面"),
        id if id == MENU_QUIT as u32 => Some("退出"),
        _ => None,
    }
}

fn draw_tray_action(draw: &DRAWITEMSTRUCT, scale: f32) {
    unsafe {
        let dc = draw.hDC;
        let bounds = draw.rcItem;
        let _ = FillRect(dc, &bounds, GetSysColorBrush(COLOR_MENU));
        let selected = draw.itemState.0 & ODS_SELECTED.0 != 0;
        if selected {
            let brush = CreateSolidBrush(COLORREF(0x00ececf8));
            let pen = CreatePen(PS_SOLID, 1, COLORREF(0x00ececf8));
            let previous_brush = SelectObject(dc, brush.into());
            let previous_pen = SelectObject(dc, pen.into());
            let _ = RoundRect(
                dc,
                bounds.left + scaled(5, scale),
                bounds.top + scaled(2, scale),
                bounds.right - scaled(5, scale),
                bounds.bottom - scaled(2, scale),
                scaled(14, scale),
                scaled(14, scale),
            );
            let _ = SelectObject(dc, previous_brush);
            let _ = SelectObject(dc, previous_pen);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(pen.into());
        }
        let Some(label) = tray_action_label(draw.itemID) else {
            return;
        };
        draw_menu_text(
            dc,
            label,
            RECT {
                left: bounds.left + scaled(13, scale),
                right: bounds.right - scaled(13, scale),
                top: bounds.top,
                bottom: bounds.bottom,
            },
            10.5,
            FW_NORMAL.0 as i32,
            COLORREF(if selected { 0x00452991 } else { 0x00261e26 }),
            scale,
        );
    }
}

fn tray_menu_anchor(rect: RECT) -> POINT {
    unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: rect.left,
                y: rect.top,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            POINT {
                x: info.rcWork.right,
                y: rect.top.clamp(info.rcWork.top, info.rcWork.bottom),
            }
        } else {
            POINT {
                x: rect.right,
                y: rect.top,
            }
        }
    }
}

fn show_tray_menu(notify: NOTIFYICONDATAW) -> i32 {
    unsafe {
        let Ok(menu) = create_tray_menu() else {
            return 0;
        };
        let window = notify.hWnd;
        let id = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: window,
            uID: notify.uID,
            ..Default::default()
        };
        // The version 4 callback does not define wParam for WM_CONTEXTMENU.
        let point = match Shell_NotifyIconGetRect(&id) {
            Ok(rect) if rect.right > rect.left && rect.bottom > rect.top => tray_menu_anchor(rect),
            _ => {
                let mut cursor = POINT::default();
                let _ = GetCursorPos(&mut cursor);
                tray_menu_anchor(RECT {
                    left: cursor.x,
                    top: cursor.y,
                    right: cursor.x,
                    bottom: cursor.y,
                })
            }
        };
        let _ = SetForegroundWindow(window);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            None,
            window,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        if choice.0 == 0 {
            let _ = Shell_NotifyIconW(NIM_SETFOCUS, &notify);
        }
        choice.0
    }
}

#[cfg(test)]
mod tray_tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::GetMenuItemCount;

    #[test]
    fn right_click_opens_the_tray_menu_in_both_shell_protocols() {
        assert_eq!(
            tray_action(LPARAM(WM_RBUTTONUP as isize), false),
            TrayAction::Menu
        );
        let modern = |event| LPARAM(((TRAY_ICON_ID << 16) | event) as isize);
        assert_eq!(tray_action(modern(WM_CONTEXTMENU), true), TrayAction::Menu);
        assert_eq!(tray_action(modern(NIN_SELECT), true), TrayAction::Open);
        assert_eq!(tray_action(modern(NIN_KEYSELECT), true), TrayAction::Open);
        assert_eq!(tray_action(modern(0x0402), true), TrayAction::None);
        assert_eq!(
            tray_action(LPARAM(WM_LBUTTONDBLCLK as isize), false),
            TrayAction::Open
        );
    }

    #[test]
    fn native_tray_menu_contains_the_header_and_both_commands() {
        unsafe {
            let menu = create_tray_menu().unwrap();
            let count = GetMenuItemCount(Some(menu));
            let commands = [MENU_OPEN as u32, MENU_QUIT as u32].map(tray_action_label);
            DestroyMenu(menu).unwrap();
            assert_eq!(count, 5);
            assert_eq!(commands, [Some("打开配置页面"), Some("退出")]);
        }
    }
}
