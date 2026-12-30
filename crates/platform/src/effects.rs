//! The animations Windows plays when a window is minimised, restored or maximised. Where we play one of our own, that of
//! Windows is switched off for this window alone, so all others keep theirs.
//!
//! Windows does not tell afterwards what it was told about a window. So each one gets a mark before anything is changed, and
//! whoever finds a mark can put the window back, also from another process. Marks end with their windows, and nothing is
//! written into the settings of Windows. One copy in a session does this at a time.
use crate::util::{hwnd, id};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;

const MARK: PCWSTR = w!("Mokabar.Still");
/// Held by the copy that does it.
const OWNER: PCWSTR = w!("Local\\MokabarMoves");
static OWNED: Mutex<Option<isize>> = Mutex::new(None);

fn own() -> bool {
    let mut owned = OWNED.lock().unwrap();
    if owned.is_none() {
        let Ok(m) = (unsafe { CreateMutexW(None, false, OWNER) }) else { return false };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let _ = unsafe { CloseHandle(m) };
            return false;
        }
        *owned = Some(m.0 as isize);
    }
    true
}
/// Be the one who does it. `false` while another copy does.
pub fn take() -> bool {
    let ours = own();
    if ours {
        restore();
    }
    ours
}
/// Put back what we have changed, and let others do it.
pub fn leave() {
    let owned = OWNED.lock().unwrap().take();
    if let Some(m) = owned {
        restore();
        let _ = unsafe { CloseHandle(HANDLE(m as _)) };
    }
}
/// Put back what a copy has left behind that did not end properly.
pub fn tidy() {
    if take() {
        leave();
    }
}
/// Put back everything, whoever has changed it. Waits for no other program.
pub fn restore() {
    unsafe extern "system" fn each(h: HWND, _: LPARAM) -> BOOL {
        let_go(id(h));
        true.into()
    }
    let _ = unsafe { EnumWindows(Some(each), LPARAM(0)) };
}

fn still(h: HWND, on: bool) -> bool {
    let on = BOOL::from(on);
    unsafe { DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as _, size_of::<BOOL>() as u32) }.is_ok()
}
/// Windows no longer moves this one. `false` when it does not let us, as with a program that runs as administrator.
pub fn hold(h: isize) -> bool {
    if held(h) {
        return true;
    }
    if unsafe { SetPropW(hwnd(h), MARK, Some(HANDLE(1 as _))) }.is_err() {
        return false;
    }
    let done = still(hwnd(h), true);
    if !done {
        let_go(h);
    }
    done
}
pub fn held(h: isize) -> bool {
    !unsafe { GetPropW(hwnd(h), MARK) }.is_invalid()
}
/// Windows moves it again. Nothing happens to one we have not held.
pub fn let_go(h: isize) {
    if held(h) {
        still(hwnd(h), false);
        let _ = unsafe { RemovePropW(hwnd(h), MARK) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_marked_for_as_long_as_it_is_held() {
        let h = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("Static"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None) }.unwrap();
        assert!(!held(id(h)));
        assert!(hold(id(h)) && hold(id(h)) && held(id(h)));
        let_go(id(h));
        assert!(!held(id(h)));
        unsafe { DestroyWindow(h) }.unwrap();
        assert!(!hold(id(h)), "it is gone");
    }
}
