//! The original Smooth on the same computer. Both take the place of the same taskbar, so this fork has to know about it.
use crate::util::local_dir;
use smooth_core::origin::ORIGINAL;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

/// Its data. Only to be read.
pub fn data_dir() -> PathBuf {
    local_dir().join(ORIGINAL)
}
static RESERVED: AtomicBool = AtomicBool::new(false);

pub fn claim(mark: &HSTRING) -> bool {
    unsafe {
        let Ok(m) = CreateMutexW(None, false, mark) else { return false };
        // A new handle stays open for the process lifetime. Never prolong another instance's lock.
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(m);
            return false;
        }
        true
    }
}

/// The original checks only its own mark, even when our bar is already on screen.
pub fn reserve_taskbar() -> bool {
    if unsafe { FindWindowW(w!("SmoothShellHost"), None) }.is_ok() || !claim(&mark("SmoothShell", &data_dir())) {
        return false;
    }
    RESERVED.store(true, Ordering::Release);
    true
}

pub fn running() -> bool {
    unsafe { FindWindowW(w!("SmoothShellHost"), None) }.is_ok() || !RESERVED.load(Ordering::Acquire) && held(&mark("SmoothShell", &data_dir()))
}

/// The name of what a running copy holds. Each data folder has its own.
pub fn mark(program: &str, data: &Path) -> HSTRING {
    let id = data.to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    HSTRING::from(format!("Local\\{program}-{id:016x}"))
}
pub fn held(mark: &HSTRING) -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, mark).map(|m| CloseHandle(m)).is_ok() }
}
