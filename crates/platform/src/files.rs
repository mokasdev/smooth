//! Finding files through an index that is there already. Nothing is indexed here.
mod everything;
pub use everything::search as everything;

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};

/// The worker can wait on this event alongside the handles it watches.
pub struct Watch(Arc<OwnedHandle>);
impl Watch {
    pub(crate) fn start(name: &str, work: impl FnOnce(HANDLE) + Send + 'static) -> Option<Self> {
        let end = Arc::new(unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None).ok()?.0) });
        let kept = Self(end.clone());
        crate::util::thread(name, move || work(HANDLE(end.as_raw_handle())));
        Some(kept)
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(HANDLE(self.0.as_raw_handle()));
        }
    }
}
/// Reports whenever something in a folder is written, renamed or deleted; sleeps in between.
pub fn watch(dir: &Path, mut post: impl FnMut() + Send + 'static) -> Option<Watch> {
    let dir = dir.to_path_buf();
    watch_found(move || Some(dir), move |_| post())
}
/// The same for a folder that has to be looked for first, which may take a while.
pub fn watch_found(find: impl FnOnce() -> Option<PathBuf> + Send + 'static, mut post: impl FnMut(&Path) + Send + 'static) -> Option<Watch> {
    Watch::start("files-watch", move |end| unsafe {
        let Some(dir) = find() else { return };
        let Ok(h) = FindFirstChangeNotificationW(&HSTRING::from(dir.as_os_str()), false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE) else { return };
        while WaitForMultipleObjects(&[end, h], false, INFINITE).0 == WAIT_OBJECT_0.0 + 1 {
            // Asked for again first, so that nothing is missed in between.
            let more = FindNextChangeNotification(h).is_ok();
            post(&dir);
            if !more {
                break;
            }
        }
        let _ = FindCloseChangeNotification(h);
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// Files and folders under the user's profile whose name contains every word of `query`.
pub fn search(query: &str, max: usize) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query)) else { return Ok(vec![]) };
    find(&home, &names, max)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, max: usize) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query)) else { return vec![] };
    let filter = format!("{names} AND NOT System.ItemPathDisplay:~<\"{home}\\\"");
    let mut out = vec![];
    for disk in crate::stats::fixed() {
        if out.len() < max {
            out.extend(find(&format!("{disk}:\\"), &filter, max - out.len()).unwrap_or_default());
        }
    }
    out
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 5] = [r"\appdata\", r"\start menu\", r"\node_modules\", r"\.git\", r"\__pycache__\"];
fn of_use(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    !path.is_empty() && !OF_NO_USE.iter().any(|p| path.contains(p))
}

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
/// What was typed, without the signs that mean something in a question.
fn words(query: &str) -> impl Iterator<Item = String> + '_ {
    query.split_whitespace().map(|w| w.replace(['"', '*', '(', ')', ':', '\0'], "")).filter(|w| !w.is_empty())
}
/// The question to the index: every word somewhere in the name.
fn names(query: &str) -> Option<String> {
    let names = words(query).map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND ");
    (!names.is_empty()).then_some(names)
}
fn find(dir: &str, filter: &str, max: usize) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    // More than needed, as the folders of programs can fill the first ones.
    let items = dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, 4 * max as u32)?.join()?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| of_use(&h.path))
        .take(max)
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn watches_a_folder_until_nobody_wants_to_know() {
        use std::sync::mpsc::{channel, RecvTimeoutError};
        let dir = std::env::temp_dir().join(format!("smooth-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = channel();
        let watch = super::watch(&dir, move || tx.send(()).unwrap_or_default());
        // It takes a moment until somebody looks.
        let heard = (0..100).any(|i| {
            std::fs::write(dir.join("a.json"), i.to_string()).unwrap();
            rx.recv_timeout(std::time::Duration::from_millis(100)).is_ok()
        });
        assert!(heard);
        drop(watch);
        // The thread has gone, and what it had to tell with it.
        let end = std::iter::repeat_with(|| rx.recv_timeout(std::time::Duration::from_secs(20))).find_map(|r| r.err());
        assert_eq!(end, Some(RecvTimeoutError::Disconnected));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn leaves_out_what_programs_keep_for_themselves() {
        for p in [r"D:\app\node_modules\.bin\tsc.cmd", r"C:\Users\me\AppData\Local\Temp\x.txt", r"C:\repo\.git\HEAD", r"C:\py\__pycache__\a.pyc", ""] {
            assert!(!super::of_use(p), "{p}");
        }
        assert!([r"C:\Users\me\Desktop\.gitignore", r"C:\Users\me\Documents\node_modules.txt"].iter().all(|p| super::of_use(p)));
    }
}
