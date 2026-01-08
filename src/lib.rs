#![warn(missing_docs)]

//! WRY host + embedding helpers.

/// Window embedding helpers.
pub mod embed;

#[cfg(feature = "host")]
/// Out-of-process (or inline) WRY host executable logic.
pub mod webview_host;
