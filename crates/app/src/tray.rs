//! 系统托盘（Windows）。
//!
//! GPUI 不提供托盘，这里直接用 Win32 实现：
//!
//! - 在 GPUI 主线程上创建一个**只收消息的隐藏窗口**（`HWND_MESSAGE`）。它与主窗口同线程，
//!   因此回调消息由 GPUI 自己的消息循环分发，不需要额外线程，也不会和窗口事件抢锁。
//! - 用 `Shell_NotifyIconW` 把图标挂到这个隐藏窗口上，图标回调消息为 [`WM_APP_TRAY`]。
//! - 左键 / 双击：显示主窗口；右键：弹出「显示窗口 / 退出」菜单。
//!
//! 「关闭时最小化到托盘」与「启动时最小化」两个设置由 [`crate::bridge`] 调这里：
//! 关闭请求被 [`crate::bridge::close_to_tray`] 拦下后，窗口只是隐藏，进程继续运行；
//! 托盘菜单的「退出」先把「允许关闭」置位，再向主窗口发 `WM_CLOSE`，走正常关闭流程。
//!
//! 非 Windows 平台提供同名的空实现（恒返回不可用），保证上层代码不必到处 `cfg`。

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

/// 主窗口句柄。
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
/// 托盘消息窗口句柄；为 0 表示尚未创建。
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
/// 已经确认要退出：此后的关闭请求不再拦截。
static ALLOW_CLOSE: AtomicBool = AtomicBool::new(false);

/// 托盘消息窗口的类名（也用于外部工具按类名查找该窗口）。
#[allow(dead_code)]
pub const TRAY_CLASS: &str = "WallhavenGoTrayWindow";
/// 托盘图标回调消息。
pub const WM_APP_TRAY: u32 = 0x8001;

const ID_SHOW: u16 = 1;
const ID_QUIT: u16 = 2;

/// 记录主窗口句柄。窗口创建后立即调用。
pub fn set_main_window(hwnd: isize) {
    MAIN_HWND.store(hwnd, Ordering::SeqCst);
}

/// 是否已经确认退出（托盘菜单的「退出」）。
#[must_use]
pub fn allow_close() -> bool {
    ALLOW_CLOSE.load(Ordering::SeqCst)
}

/// 托盘是否已就绪。
#[must_use]
pub fn is_ready() -> bool {
    TRAY_HWND.load(Ordering::SeqCst) != 0
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::Ordering;

    use super::{ALLOW_CLOSE, ID_QUIT, ID_SHOW, MAIN_HWND, TRAY_HWND, WM_APP_TRAY};

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        GetCursorPos, LoadIconW, PostMessageW, RegisterClassExW, SetForegroundWindow, ShowWindow,
        TrackPopupMenu, HMENU, HWND_MESSAGE, MF_STRING, SW_HIDE, SW_MINIMIZE, SW_RESTORE,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSEXW,
    };

    /// 确保托盘图标存在；成功返回 `true`。幂等。
    ///
    /// 失败时（没有资源管理器、Shell 不可用等）返回 `false`，调用方应退回「最小化到任务栏」。
    #[must_use]
    pub fn ensure() -> bool {
        if super::is_ready() {
            return true;
        }
        // SAFETY: 全部调用都在 GPUI 主线程上，窗口与图标都归本线程所有；
        // 类名与窗口名是静态宽字符串，图标资源 ID 1 由 build.rs 嵌入。
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else {
                return false;
            };
            let instance = HINSTANCE(module.0);

            let class = w!("WallhavenGoTrayWindow");
            let wc = WNDCLASSEXW {
                cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0),
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            // 已注册时返回 0，可以忽略。
            let _ = RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!("Wallhaven Go"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                HMENU::default(),
                instance,
                None,
            );
            if hwnd.0 == 0 {
                return false;
            }

            // 图标资源 ID 1 来自 assets/icon.rc（`1 ICON "icon.ico"`）。
            // MAKEINTRESOURCE(1)：把整数资源 ID 直接当作指针传，不是悬垂指针。
            #[allow(clippy::manual_dangling_ptr)]
            let icon = LoadIconW(instance, PCWSTR(1 as *const u16)).unwrap_or_default();

            let tip: Vec<u16> = "Wallhaven Go".encode_utf16().chain([0]).collect();
            let mut sz_tip = [0u16; 128];
            let len = tip.len().min(sz_tip.len());
            sz_tip[..len].copy_from_slice(&tip[..len]);

            let data = NOTIFYICONDATAW {
                cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_APP_TRAY,
                hIcon: icon,
                szTip: sz_tip,
                ..Default::default()
            };

            if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                let _ = DestroyWindow(hwnd);
                return false;
            }
            TRAY_HWND.store(hwnd.0, Ordering::SeqCst);
            true
        }
    }

    /// 隐藏主窗口（托盘可用时用它代替关闭）。
    pub fn hide_main_window() {
        show(SW_HIDE);
    }

    /// 显示并激活主窗口（从托盘恢复时用）。
    pub fn show_main_window() {
        let raw = MAIN_HWND.load(Ordering::SeqCst);
        if raw == 0 {
            return;
        }
        // SAFETY: 句柄由本进程主线程创建，且在主线程上调用。
        // SW_RESTORE 同时处理「已隐藏」与「已最小化」两种状态。
        unsafe {
            let _ = ShowWindow(HWND(raw), SW_RESTORE);
            let _ = SetForegroundWindow(HWND(raw));
        }
    }

    /// 最小化主窗口到任务栏（托盘不可用时的退路）。
    pub fn minimize_main_window() {
        show(SW_MINIMIZE);
    }

    /// 托盘菜单的「退出」：放行关闭请求并向主窗口发 `WM_CLOSE`。
    pub fn request_quit() {
        ALLOW_CLOSE.store(true, Ordering::SeqCst);
        let raw = MAIN_HWND.load(Ordering::SeqCst);
        if raw == 0 {
            return;
        }
        // SAFETY: 同上；WM_CLOSE 由 GPUI 的窗口过程处理，走正常的关闭回调。
        unsafe {
            let _ = PostMessageW(HWND(raw), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    fn show(command: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD) {
        let raw = MAIN_HWND.load(Ordering::SeqCst);
        if raw == 0 {
            return;
        }
        // SAFETY: 句柄由本进程主线程创建，且在主线程上调用。
        unsafe {
            let _ = ShowWindow(HWND(raw), command);
        }
    }

    /// 托盘消息窗口的过程。
    ///
    /// # Safety
    ///
    /// 由系统调用；参数由 Win32 保证有效。
    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_APP_TRAY => {
                let mouse = (lparam.0 & 0xFFFF) as u32;
                match mouse {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_main_window(),
                    WM_RBUTTONUP => show_menu(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    /// 弹出托盘右键菜单并执行所选项。
    ///
    /// # Safety
    ///
    /// 只在托盘消息窗口的过程里调用（主线程）。
    unsafe fn show_menu(hwnd: HWND) {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(menu, MF_STRING, usize::from(ID_SHOW), w!("显示窗口"));
        let _ = AppendMenuW(menu, MF_STRING, usize::from(ID_QUIT), w!("退出"));

        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        // 让菜单能正常关闭：弹出前必须把前景给到菜单所属窗口。
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            0,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);

        match command.0 as u16 {
            ID_SHOW => show_main_window(),
            ID_QUIT => request_quit(),
            _ => {}
        }
    }
}

#[cfg(not(windows))]
mod imp {
    /// 非 Windows 平台没有托盘。
    #[must_use]
    pub fn ensure() -> bool {
        false
    }

    /// 空实现。
    pub fn hide_main_window() {}
    /// 空实现。
    pub fn show_main_window() {}
    /// 空实现。
    pub fn minimize_main_window() {}
    /// 空实现。
    pub fn request_quit() {}
}

// `show_main_window` / `request_quit` 目前只在托盘窗口过程里调用；仍然导出，便于将来从界面触发。
#[allow(unused_imports)]
pub use imp::{ensure, hide_main_window, minimize_main_window, request_quit, show_main_window};
