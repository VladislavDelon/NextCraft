//! NextCraft window branding for spawned game processes.
//!
//! After the launcher spawns Minecraft (javaw/java) or the NextCraft Engine,
//! a background thread locates the game window by PID via `EnumWindows`,
//! sets the window title to `NextCraft — …` and applies the NextCraft icon
//! through `WM_SETICON` (small + big), which also updates the taskbar.
//!
//! This uses only public Win32 APIs on the window the OS already created —
//! no game files, saves or client code are touched. Vanilla, Fabric and
//! NeoForge profiles are all supported identically.
//!
//! Disable with `NEXTCRAFT_BRAND_WINDOW=0`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Embedded NextCraft icon (multi-resolution .ico used by the installer).
const ICON_ICO: &[u8] = include_bytes!("../icons/icon.ico");

const POLL_INTERVAL: Duration = Duration::from_millis(700);
const FIND_TIMEOUT: Duration = Duration::from_secs(300);
const REAPPLY_WINDOW: Duration = Duration::from_secs(30);
const REAPPLY_EVERY: Duration = Duration::from_secs(3);

/// Starts branding `pid`'s visible window in the background.
pub fn brand_game_window(pid: u32, title: &str) {
    if std::env::var("NEXTCRAFT_BRAND_WINDOW")
        .map(|v| v == "0" || v.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
    {
        return;
    }
    let title = title.to_string();
    std::thread::spawn(move || brand_loop(pid, &title));
}

fn brand_loop(pid: u32, title: &str) {
    let deadline = Instant::now() + FIND_TIMEOUT;
    let icon_path = ensure_icon_file();
    let mut branded_at: Option<Instant> = None;
    let mut last_apply: Option<Instant> = None;

    while Instant::now() < deadline {
        let hwnds = find_windows_by_pid(pid);
        if !hwnds.is_empty() {
            let now = Instant::now();
            let should_apply = match (branded_at, last_apply) {
                (None, _) => true,
                (Some(first), Some(last)) => {
                    now.duration_since(first) < REAPPLY_WINDOW
                        && now.duration_since(last) >= REAPPLY_EVERY
                }
                _ => false,
            };
            if should_apply {
                for hwnd in &hwnds {
                    apply_branding(*hwnd, title, icon_path.as_deref());
                }
                if branded_at.is_none() {
                    branded_at = Some(now);
                }
                last_apply = Some(now);
            }
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn ensure_icon_file() -> Option<PathBuf> {
    let path = std::env::temp_dir().join("nextcraft-brand.ico");
    if !path.exists() {
        let _ = std::fs::write(&path, ICON_ICO);
    }
    path.exists().then_some(path)
}

#[cfg(windows)]
fn find_windows_by_pid(pid: u32) -> Vec<*mut std::ffi::c_void> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
    };
    use windows_sys::core::BOOL;

    struct Ctx {
        pid: u32,
        hwnds: Vec<HWND>,
    }

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut Ctx);
        let mut wpid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut wpid);
        if wpid == ctx.pid && IsWindowVisible(hwnd) != 0 {
            ctx.hwnds.push(hwnd);
        }
        1
    }

    let mut ctx = Ctx { pid, hwnds: Vec::new() };
    unsafe {
        EnumWindows(Some(cb), &mut ctx as *mut Ctx as LPARAM);
    }
    ctx.hwnds
}

#[cfg(not(windows))]
fn find_windows_by_pid(_pid: u32) -> Vec<*mut std::ffi::c_void> {
    Vec::new()
}

#[cfg(windows)]
fn apply_branding(hwnd: *mut std::ffi::c_void, title: &str, icon_path: Option<&std::path::Path>) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        LoadImageW, SendMessageW, SetWindowTextW, IMAGE_ICON, LR_LOADFROMFILE, WM_SETICON,
    };

    unsafe {
        // Title
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        SetWindowTextW(hwnd as HWND, wide.as_ptr());

        // Icon — small (titlebar/taskbar) and big (alt-tab)
        if let Some(path) = icon_path {
            let wide_path: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            for (wparam, size) in [(0usize, 16i32), (1usize, 32i32)] {
                let icon = LoadImageW(
                    std::ptr::null_mut(),
                    wide_path.as_ptr(),
                    IMAGE_ICON,
                    size,
                    size,
                    LR_LOADFROMFILE,
                );
                if !icon.is_null() {
                    SendMessageW(hwnd as HWND, WM_SETICON, wparam, icon as isize);
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn apply_branding(_hwnd: *mut std::ffi::c_void, _title: &str, _icon_path: Option<&std::path::Path>) {}
