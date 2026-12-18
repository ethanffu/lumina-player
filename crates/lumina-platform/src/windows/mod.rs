//! Windows platform integration modules.
//!
//! W3 provides the single-instance named-pipe IPC transport and its pure
//! logic helpers. Compass declares this module behind
//! `#[cfg(target_os = "windows")]` in `crates/lumina-platform/src/lib.rs`
//! and re-exports the IPC entry points from `crates/lumina-platform/src/ipc.rs`.

pub mod ipc;
pub mod ipc_logic;
pub mod notify;
pub mod notify_logic;
pub mod tray;
pub mod tray_logic;
