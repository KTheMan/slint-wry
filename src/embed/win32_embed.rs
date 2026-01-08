//! Win32 Window Embedding Utilities
//!
//! Provides functions to find and embed child windows
//! using Win32 APIs.

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, SetParent, SetWindowPos, HWND_NOTOPMOST,
    HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
};

use std::sync::{Arc, Mutex};
use tracing::{error, info, warn};

/// Result of window search
#[cfg(target_os = "windows")]
#[derive(Debug, Clone)]
pub struct WindowInfo {
    /// The window handle
    pub hwnd: HWND,
    /// The window title
    pub title: String,
    /// The process ID
    pub process_id: u32,
}

/// Finds a window by its title (exact match or contains)
#[cfg(target_os = "windows")]
pub fn find_window_by_title(title_contains: &str) -> Option<WindowInfo> {
    info!("🔍 Searching for window containing: '{}'", title_contains);

    let search_title = title_contains.to_lowercase();
    let result: Arc<Mutex<Option<WindowInfo>>> = Arc::new(Mutex::new(None));
    let result_clone = Arc::clone(&result);

    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_callback),
            LPARAM(&(search_title, result_clone) as *const _ as isize),
        );
    }

    let found = result.lock().unwrap().clone();

    if let Some(ref window) = found {
        info!(
            "✅ Found window: '{}' (HWND: {:?}, PID: {})",
            window.title, window.hwnd, window.process_id
        );
    } else {
        warn!("❌ Window not found containing: '{}'", title_contains);
    }

    found
}

/// Callback for EnumWindows
#[cfg(target_os = "windows")]
unsafe extern "system" fn enum_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let (search_title, result) = &*(lparam.0 as *const (String, Arc<Mutex<Option<WindowInfo>>>));

    // Get window title
    let mut title_buf = [0u16; 512];
    let len = GetWindowTextW(hwnd, &mut title_buf);

    if len > 0 {
        let title = String::from_utf16_lossy(&title_buf[..len as usize]);

        // Check if title contains search string (case-insensitive)
        if title.to_lowercase().contains(search_title) {
            // Get process ID
            let mut process_id = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut process_id));

            *result.lock().unwrap() = Some(WindowInfo {
                hwnd,
                title,
                process_id,
            });

            return BOOL(0); // Stop enumeration
        }
    }

    BOOL(1) // Continue enumeration
}

/// Embeds a child window into a parent window
#[cfg(target_os = "windows")]
pub fn embed_window(child_hwnd: HWND, parent_hwnd: HWND) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, HWND_TOP,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
        WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_APPWINDOW,
        WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
    };

    info!(
        "🔧 Embedding child window {:?} into parent {:?}",
        child_hwnd, parent_hwnd
    );

    unsafe {
        // Remove window decorations (titlebar, border, sys menu, etc.) and ensure child styles
        info!("Removing window decorations and enabling child window flags...");
        let current_style = GetWindowLongPtrW(child_hwnd, GWL_STYLE) as u32;
        let new_style = (current_style
            & !(WS_CAPTION.0
                | WS_THICKFRAME.0
                | WS_SYSMENU.0
                | WS_MAXIMIZEBOX.0
                | WS_MINIMIZEBOX.0
                | WS_BORDER.0))
            | WS_CHILD.0
            | WS_CLIPCHILDREN.0
            | WS_CLIPSIBLINGS.0
            | WS_VISIBLE.0;
        SetWindowLongPtrW(child_hwnd, GWL_STYLE, new_style as isize);

        // Drop app-level extended style so the child doesn't appear in task switchers
        let current_ex_style = GetWindowLongPtrW(child_hwnd, GWL_EXSTYLE) as u32;
        let new_ex_style = current_ex_style & !WS_EX_APPWINDOW.0;
        SetWindowLongPtrW(child_hwnd, GWL_EXSTYLE, new_ex_style as isize);

        // Set parent relationship
        info!("Calling SetParent...");
        let prev_parent = SetParent(child_hwnd, parent_hwnd);
        if let Err(e) = prev_parent {
            let err_msg = format!("❌ Failed to set parent: {}", e);
            error!("{}", err_msg);
            return Err(err_msg);
        }
        if prev_parent.as_ref().unwrap().0 == 0 as *mut _ {
            let err_msg = "❌ SetParent returned NULL (failed)".to_string();
            error!("{}", err_msg);
            return Err(err_msg);
        }

        info!(
            "✅ SetParent succeeded, previous parent was: {:?}",
            prev_parent.unwrap()
        );

        // Force window to redraw with new style
        SetWindowPos(
            child_hwnd,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED
                | SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_SHOWWINDOW,
        )
        .ok();

        info!("✅ Window decorations removed and style updated");
        Ok(())
    }
}

/// Positions and sizes the child window within the parent
#[cfg(target_os = "windows")]
pub fn position_child_window(
    child_hwnd: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<(), String> {
    info!(
        "📐 Positioning child window to ({}, {}) size {}x{}",
        x, y, width, height
    );

    unsafe {
        let success = SetWindowPos(
            child_hwnd,
            HWND_TOP,
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );

        if success.is_err() {
            let err_msg = "❌ SetWindowPos failed".to_string();
            error!("{}", err_msg);
            return Err(err_msg);
        }

        info!("✅ Successfully positioned child window");
        Ok(())
    }
}

/// Attempts to find and embed a window by title into the parent window
/// Returns the window info if successful
#[cfg(target_os = "windows")]
pub fn find_and_embed_window(
    title_contains: &str,
    parent_hwnd: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<WindowInfo, String> {
    // Find the child window
    let window = find_window_by_title(title_contains)
        .ok_or_else(|| format!("Could not find window containing '{}'", title_contains))?;

    // Embed it
    embed_window(window.hwnd, parent_hwnd)?;

    // Position it
    position_child_window(window.hwnd, x, y, width, height)?;

    info!(
        "✅ Successfully embedded and positioned window '{}'",
        window.title
    );
    Ok(window)
}

/// Sets the owner window to ensure Z-order stays above the parent but below other apps
#[cfg(target_os = "windows")]
pub fn set_window_owner(child_hwnd: HWND, owner_hwnd: HWND) -> Result<(), String> {
    use windows::Win32::Foundation::SetLastError;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GWLP_HWNDPARENT};

    info!(
        "🔗 Setting owner of child {:?} to parent {:?}",
        child_hwnd, owner_hwnd
    );

    unsafe {
        SetLastError(windows::Win32::Foundation::ERROR_SUCCESS);
        let previous = SetWindowLongPtrW(child_hwnd, GWLP_HWNDPARENT, owner_hwnd.0 as isize);
        if previous == 0 {
            let err = windows::core::Error::from_win32();
            if err.code().0 != 0 {
                let msg = format!("❌ Failed to set window owner: {}", err);
                error!("{}", msg);
                return Err(msg);
            }
        }

        // Explicitly drop any global TOPMOST flag so other applications can occlude the settings window
        let set_pos = SetWindowPos(
            child_hwnd,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
        if set_pos.is_err() {
            let msg = "❌ Failed to clear TOPMOST style after setting owner".to_string();
            warn!("{}", msg);
            return Err(msg);
        }
    }

    info!("✅ Owner relationship configured and TOPMOST cleared");
    Ok(())
}
