#![cfg(target_os = "linux")]

use std::collections::HashSet;

use tracing::{error, info, warn};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt, Window,
};
use x11rb::rust_connection::RustConnection;

/// Information about a discovered X11 window.
#[derive(Debug, Clone)]
pub struct WindowInfo {
    /// Raw X11 window identifier
    pub window: Window,
    /// Window title (best-effort)
    pub title: String,
    /// Optional owning process identifier pulled from _NET_WM_PID
    pub pid: Option<u32>,
}

fn connect() -> Result<(RustConnection, usize), String> {
    RustConnection::connect(None).map_err(|err| err.to_string())
}

fn intern_atom(conn: &RustConnection, name: &str) -> Result<Atom, String> {
    Ok(conn
        .intern_atom(false, name.as_bytes())
        .map_err(|err| err.to_string())?
        .reply()
        .map_err(|err| err.to_string())?
        .atom)
}

fn read_utf8_property(
    conn: &RustConnection,
    window: Window,
    property: Atom,
    utf8_atom: Atom,
) -> Option<String> {
    let reply = conn
        .get_property(false, window, property, utf8_atom, 0, u32::MAX)
        .ok()?
        .reply()
        .ok()?;

    if reply.value.is_empty() {
        return None;
    }

    String::from_utf8(reply.value).ok()
}

fn read_string_property(conn: &RustConnection, window: Window, property: Atom) -> Option<String> {
    let type_atom: Atom = AtomEnum::STRING.into();
    let reply = conn
        .get_property(false, window, property, type_atom, 0, u32::MAX)
        .ok()?
        .reply()
        .ok()?;

    if reply.value.is_empty() {
        return None;
    }

    Some(String::from_utf8_lossy(&reply.value).into_owned())
}

fn get_window_title(
    conn: &RustConnection,
    window: Window,
    net_wm_name: Atom,
    utf8_string: Atom,
) -> Option<String> {
    read_utf8_property(conn, window, net_wm_name, utf8_string)
        .or_else(|| read_string_property(conn, window, AtomEnum::WM_NAME.into()))
}

fn get_window_pid(conn: &RustConnection, window: Window, net_wm_pid: Atom) -> Option<u32> {
    let type_atom: Atom = AtomEnum::CARDINAL.into();
    let reply = conn
        .get_property(false, window, net_wm_pid, type_atom, 0, 1)
        .ok()?
        .reply()
        .ok()?;

    if reply.value.len() < 4 {
        return None;
    }

    let mut buf = [0u8; 4];
    buf.copy_from_slice(&reply.value[..4]);
    Some(u32::from_ne_bytes(buf))
}

/// Searches the X11 window tree for a window whose title contains the provided substring (case-insensitive).
pub fn find_window_by_title(title_contains: &str) -> Option<WindowInfo> {
    info!("🔍 (X11) searching for window containing '{title_contains}'");
    let search = title_contains.to_lowercase();

    let (conn, screen_index) = match connect() {
        Ok(tuple) => tuple,
        Err(err) => {
            error!("Failed to connect to X server: {err}");
            return None;
        }
    };

    let setup = conn.setup();
    let root = setup.roots[screen_index].root;

    let utf8_atom = match intern_atom(&conn, "UTF8_STRING") {
        Ok(atom) => atom,
        Err(err) => {
            error!("Failed to intern UTF8_STRING atom: {err}");
            return None;
        }
    };
    let net_wm_name = intern_atom(&conn, "_NET_WM_NAME").unwrap_or(AtomEnum::WM_NAME.into());
    let net_wm_pid = intern_atom(&conn, "_NET_WM_PID").ok();

    let mut stack = vec![root];
    let mut visited = HashSet::new();

    while let Some(window) = stack.pop() {
        if !visited.insert(window) {
            continue;
        }

        if let Some(title) = get_window_title(&conn, window, net_wm_name, utf8_atom) {
            if title.to_lowercase().contains(&search) {
                let pid = net_wm_pid.and_then(|pid_atom| get_window_pid(&conn, window, pid_atom));
                info!("✅ (X11) found window '{title}' (window id={window}, pid={pid:?})");
                return Some(WindowInfo { window, title, pid });
            }
        }

        if let Ok(cookie) = conn.query_tree(window) {
            if let Ok(reply) = cookie.reply() {
                stack.extend(reply.children);
            }
        }
    }

    warn!("❌ (X11) window containing '{title_contains}' not found");
    None
}

/// Reparents the given child window into the specified parent window.
pub fn embed_window(child: Window, parent: Window) -> Result<(), String> {
    info!("🔧 (X11) embedding child window {child} into parent {parent}");
    let (conn, _) = connect()?;

    conn.change_window_attributes(child, &ChangeWindowAttributesAux::new())
        .map_err(|err| err.to_string())?;
    conn.reparent_window(child, parent, 0, 0)
        .map_err(|err| err.to_string())?;
    conn.map_window(child).map_err(|err| err.to_string())?;
    conn.flush().map_err(|err| err.to_string())?;
    Ok(())
}

/// Positions and resizes the child window inside the parent region.
pub fn position_child_window(
    child: Window,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<(), String> {
    info!("📐 (X11) positioning child window {child} to ({x}, {y}) size {width}x{height}");
    let (conn, _) = connect()?;

    let width = width.max(1) as u32;
    let height = height.max(1) as u32;
    conn.configure_window(
        child,
        &ConfigureWindowAux::new()
            .x(x)
            .y(y)
            .width(width)
            .height(height),
    )
    .map_err(|err| err.to_string())?;
    conn.flush().map_err(|err| err.to_string())?;
    Ok(())
}
