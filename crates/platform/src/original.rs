//! The original Smooth on the same computer. Both take the place of the same taskbar, so this fork has to know about it.
use crate::util::local_dir;
use smooth_core::origin::ORIGINAL;
use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

/// Its data. Only to be read.
pub fn data_dir() -> PathBuf {
    local_dir().join(ORIGINAL)
}
/// Whether a copy of it runs, whatever data folder that one has.
pub fn running() -> bool {
    // The window comes a moment after the start, the mark is there from the beginning.
    unsafe { FindWindowW(w!("SmoothShellHost"), None) }.is_ok() || held(&mark("SmoothShell", &data_dir()))
}

/// The name of what a running copy holds. Each data folder has its own.
pub fn mark(program: &str, data: &Path) -> HSTRING {
    let id = data.to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    HSTRING::from(format!("Local\\{program}-{id:016x}"))
}
pub fn held(mark: &HSTRING) -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, mark).map(|m| CloseHandle(m)).is_ok() }
}
