//! Platform embedding helpers.

#[cfg(target_os = "windows")]
pub mod win32_embed;

#[cfg(target_os = "linux")]
pub mod linux_embed;
