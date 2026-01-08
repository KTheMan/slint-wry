#![cfg(feature = "host")]
#![cfg_attr(not(target_os = "windows"), allow(dead_code, unused_variables))]

use anyhow::Result;
use clap::Parser;
use directories::ProjectDirs;

/// Environment variable toggled when launching the inline webview host mode.
pub const INLINE_MODE_ENV_VAR: &str = "ARCHFORM_WEBVIEW_HOST_MODE";

/// Launches a standalone WRY-powered WebView window.
#[derive(Debug, Parser, Clone)]
#[command(author, version, about = "WRY WebView host process", long_about = None)]
pub struct HostArgs {
    /// The URL to load. Defaults to a diagnostic placeholder when omitted.
    pub url: Option<String>,

    /// Window title used when spawning and when searching for embedding.
    #[arg(long, default_value = "Camera HMI - ArchForm")]
    pub title: String,

    /// Initial window width in logical pixels.
    #[arg(long, default_value_t = 1200)]
    pub width: u32,

    /// Initial window height in logical pixels.
    #[arg(long, default_value_t = 800)]
    pub height: u32,

    /// Optional title substring of the parent window to embed into (case-insensitive).
    #[arg(long)]
    pub parent_title: Option<String>,

    /// Optional parent HWND expressed as a decimal or hex number (overrides title lookup).
    #[arg(long)]
    pub parent_hwnd: Option<u64>,

    /// X offset inside the parent client area when embedded.
    #[arg(long, default_value_t = 0)]
    pub offset_x: i32,

    /// Y offset inside the parent client area when embedded.
    #[arg(long, default_value_t = 0)]
    pub offset_y: i32,
}

/// Entry point used by both the standalone binary and inline host mode.
pub fn run_from_cli() -> Result<()> {
    init_tracing();
    let args = HostArgs::parse();
    run_platform(args)
}

/// Initializes the tracing subscriber for logging.
fn init_tracing() {
    use tracing_subscriber::{fmt, EnvFilter};

    let env = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = fmt()
        .with_env_filter(env)
        .with_target(false)
        .compact()
        .try_init();
}

#[cfg(target_os = "windows")]
/// Runs the webview host on Windows.
pub fn run_platform(args: HostArgs) -> Result<()> {
    use anyhow::Context;
    use tao::{
        dpi::LogicalSize,
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };
    use tracing::{info, warn};
    use wry::WebViewBuilder;

    let url = args
        .url
        .as_deref()
        .unwrap_or("https://www.bing.com")
        .to_string();

    info!(target: "webview_host", %url, title = %args.title, "Creating WRY webview");

    if let Some(path) = prepare_user_data_dir() {
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &path);
        info!(
            target: "webview_host",
            path = %path.display(),
            "Configured WebView2 user data folder"
        );
    }

    let embed_requested = args.parent_hwnd.is_some() || args.parent_title.is_some();
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(args.title.clone())
        .with_decorations(false)
        .with_visible(!embed_requested)
        .with_inner_size(LogicalSize::new(args.width as f64, args.height as f64))
        .build(&event_loop)
        .context("Failed to create webview window")?;

    let webview = WebViewBuilder::new(&window)
        .with_url(&url)
        .with_visible(true)
        .build()
        .context("Failed to build WRY WebView")?;

    if embed_requested {
        match embed_window_into_parent(&window, &args) {
            Ok(()) => info!(target: "webview_host", "Embedded webview host window"),
            Err(err) => {
                warn!(target: "webview_host", error = %err, "Failed to embed webview host window; falling back to standalone");
                window.set_visible(true);
            }
        }
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent { event, .. }
                if matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed) =>
            {
                *control_flow = ControlFlow::Exit;
            }
            Event::LoopDestroyed => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }

        // keep the webview alive for the duration of the loop
        let _ = &webview;
    });
}

#[cfg(target_os = "windows")]
/// Embeds the webview window into a parent window on Windows.
fn embed_window_into_parent(window: &tao::window::Window, args: &HostArgs) -> Result<()> {
    use crate::embed::win32_embed;
    use anyhow::Context;
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::Foundation::HWND;

    let parent_hwnd = if let Some(raw) = args.parent_hwnd {
        HWND(raw as isize as *mut _)
    } else if let Some(title) = &args.parent_title {
        let info = win32_embed::find_window_by_title(title)
            .with_context(|| format!("Parent window containing '{title}' not found"))?;
        info.hwnd
    } else {
        return Ok(());
    };

    let raw_hwnd = window.hwnd();
    let child_hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
    let width = args.width.min(i32::MAX as u32) as i32;
    let height = args.height.min(i32::MAX as u32) as i32;

    win32_embed::embed_window(child_hwnd, parent_hwnd).map_err(|err| anyhow::anyhow!(err))?;
    win32_embed::position_child_window(child_hwnd, args.offset_x, args.offset_y, width, height)
        .map_err(|err| anyhow::anyhow!(err))?;

    Ok(())
}

#[cfg(target_os = "linux")]
/// Runs the webview host on Linux.
pub fn run_platform(args: HostArgs) -> Result<()> {
    use anyhow::Context;
    use tao::{
        dpi::LogicalSize,
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };
    use tracing::{info, warn};
    use wry::WebViewBuilder;

    let url = args
        .url
        .as_deref()
        .unwrap_or("https://www.bing.com")
        .to_string();

    info!(target: "webview_host", %url, title = %args.title, "Creating WRY webview (Linux)");

    let embed_requested = args.parent_hwnd.is_some() || args.parent_title.is_some();
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(args.title.clone())
        .with_decorations(false)
        .with_visible(!embed_requested)
        .with_inner_size(LogicalSize::new(args.width as f64, args.height as f64))
        .build(&event_loop)
        .context("Failed to create webview window")?;

    let webview = WebViewBuilder::new(&window)
        .with_url(&url)
        .with_visible(true)
        .build()
        .context("Failed to build WRY WebView")?;

    if embed_requested {
        match embed_window_into_parent(&window, &args) {
            Ok(()) => info!(target: "webview_host", "Embedded webview host window (Linux)"),
            Err(err) => {
                warn!(target: "webview_host", error = %err, "Failed to embed webview host window; falling back to standalone");
                window.set_visible(true);
            }
        }
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent { event, .. }
                if matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed) =>
            {
                *control_flow = ControlFlow::Exit;
            }
            Event::LoopDestroyed => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }

        let _ = &webview;
    });

    Ok(())
}

#[cfg(target_os = "linux")]
/// Embeds the webview window into a parent window on Linux.
fn embed_window_into_parent(window: &tao::window::Window, args: &HostArgs) -> Result<()> {
    use crate::embed::linux_embed;
    use anyhow::Context;
    use tao::platform::unix::WindowExtUnix;

    let parent_window = if let Some(raw) = args.parent_hwnd {
        raw as u32
    } else if let Some(title) = &args.parent_title {
        linux_embed::find_window_by_title(title)
            .with_context(|| format!("Parent window containing '{title}' not found"))?
            .window
    } else {
        return Ok(());
    };

    let child_window = window
        .xlib_window()
        .ok_or_else(|| anyhow::anyhow!("Unable to access X11 window handle from tao window"))?
        as u32;

    linux_embed::embed_window(child_window, parent_window)
        .context("Failed to embed webview host window")?;
    linux_embed::position_child_window(
        child_window,
        args.offset_x,
        args.offset_y,
        args.width as i32,
        args.height as i32,
    )
    .context("Failed to position embedded webview host window")?;

    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
/// Fallback for unsupported platforms.
pub fn run_platform(args: HostArgs) -> Result<()> {
    println!(
        "webview_host embedding is currently supported on Windows and Linux only. Requested URL: {}",
        args.url.as_deref().unwrap_or_default()
    );
    Ok(())
}

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(target_os = "windows")]
/// Prepares the user data directory for WebView2.
fn prepare_user_data_dir() -> Option<PathBuf> {
    use tracing::warn;

    let project_dirs = ProjectDirs::from("com", "ArchForm", "LaserCoordinatorWebView")?;
    let path = project_dirs.data_local_dir().join("wry_host");
    if let Err(err) = std::fs::create_dir_all(&path) {
        warn!(
            target: "webview_host",
            error = %err,
            path = %path.display(),
            "Failed to prepare WebView2 user data directory"
        );
        None
    } else {
        Some(path)
    }
}

#[derive(Debug, Clone)]
/// Launch mode for the webview host process.
pub enum HostExecutable {
    /// Dedicated `webview_host.exe` binary located beside the main executable.
    Dedicated(PathBuf),
    /// Inline mode that relaunches `archform_laser_computer.exe` with a hidden env flag.
    InlineSelf(PathBuf),
}

impl HostExecutable {
    /// Returns the path used to launch the host.
    pub fn path(&self) -> &Path {
        match self {
            HostExecutable::Dedicated(path) => path,
            HostExecutable::InlineSelf(path) => path,
        }
    }

    /// Returns true when the inline mode is being used.
    pub fn is_inline(&self) -> bool {
        matches!(self, HostExecutable::InlineSelf(_))
    }

    /// Builds a `Command` configured for the corresponding launch mode.
    pub fn command(&self) -> Command {
        match self {
            HostExecutable::Dedicated(path) => Command::new(path),
            HostExecutable::InlineSelf(path) => {
                let mut cmd = Command::new(path);
                cmd.env(INLINE_MODE_ENV_VAR, "1");
                cmd
            }
        }
    }

    /// Human-readable description for logging.
    pub fn describe(&self) -> Cow<'_, str> {
        match self {
            HostExecutable::Dedicated(path) => Cow::Owned(path.display().to_string()),
            HostExecutable::InlineSelf(_) => Cow::Borrowed("inline self"),
        }
    }
}

/// Locates the webview host executable, either dedicated or inline.
pub fn locate_host_executable() -> anyhow::Result<HostExecutable> {
    let current_exe = std::env::current_exe()?;
    let fallback = HostExecutable::InlineSelf(current_exe.clone());

    if let Some(parent) = current_exe.parent() {
        let candidate_names: &[&str] = if cfg!(windows) {
            &["webview_host.exe", "webview_host"]
        } else {
            &["webview_host"]
        };

        for name in candidate_names {
            let candidate = parent.join(name);
            if candidate.exists() {
                return Ok(HostExecutable::Dedicated(candidate));
            }
        }
    }

    Ok(fallback)
}
