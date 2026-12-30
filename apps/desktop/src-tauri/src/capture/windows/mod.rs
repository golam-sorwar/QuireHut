//! Windows capture engine and stills.
#[cfg(target_os = "windows")]
pub mod engine;
#[cfg(any(target_os = "windows", test))]
pub mod still;

#[cfg(target_os = "windows")]
pub use engine::WindowsEngine;
