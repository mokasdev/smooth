//! What ties this fork to the original Smooth: the name in the texts, and the data that comes along at the first start.
//! The original may be running meanwhile. It is only read, never changed.
use crate::store::{write_atomic, Open, Seal};
use serde_json::Value;
use std::io::{ErrorKind, Result};
use std::path::Path;
use std::time::Duration;

/// What the original is called, in its texts and as the folder with its data.
pub const ORIGINAL: &str = "Smooth";

const STASH: &str = "stash.json";
/// What the user keeps. The rest of that folder is about the original itself (`update.json`, `taskbar.txt`, `timer.json`,
/// `crash.txt`, `claude-line.txt`), or comes again by itself (`claude.json`, `calendars`).
const KEPT: [&str; 6] = ["config.toml", "todos.json", "events.json", "habits.json", "screen.json", STASH];
/// Names what is still to come. As long as this file is there, the copy is not complete.
const PENDING: &str = "from-smooth.json";

/// What came of copying.
#[derive(Debug, Default, PartialEq)]
pub struct Brought {
    /// Could not be copied this time.
    pub missing: Vec<String>,
    /// Something of our own was in the way, and is now a file with `.before` at the end.
    pub aside: bool,
}

/// Copy what the user keeps from the data folder of the original to a new one of ours, or go on with what was missing the last
/// time. `None` if there is nothing to do.
pub fn bring(from: &Path, to: &Path, open: Open, seal: Seal) -> Option<Brought> {
    let note = to.join(PENDING);
    // No folder yet, or one with nothing but a note that was only half written.
    let new = std::fs::read_dir(to).into_iter().flatten().flatten().all(|e| e.path().extension().is_some_and(|x| x == "tmp"));
    let mut missing: Vec<String> = if new && from.is_dir() { KEPT.map(String::from).to_vec() } else { serde_json::from_str(&crate::store::read(&note)?).unwrap_or(KEPT.map(String::from).to_vec()) };
    missing.retain(|name| KEPT.contains(&name.as_str()));
    let write_note = |names: &[String]| patiently(|| write_atomic(&note, serde_json::to_string(names)?.as_bytes()));
    // Without the note a copy that is cut short would look complete.
    if new && write_note(&missing).is_err() {
        return Some(Brought { missing, aside: false });
    }
    let mut aside = false;
    missing.retain(|name| match bring_one(name, from, to, open, seal) {
        Ok(moved) => {
            aside |= moved;
            false
        }
        Err(_) => true,
    });
    let _ = write_note(&missing);
    if missing.is_empty() {
        let _ = std::fs::remove_file(note);
    }
    Some(Brought { missing, aside })
}

/// Says whether something of ours had to make room.
fn bring_one(name: &str, from: &Path, to: &Path, open: Open, seal: Seal) -> Result<bool> {
    let Some(mut bytes) = read(&from.join(name))? else { return Ok(false) };
    if name == STASH {
        // The list was read first and is written last, so it names no picture that has not come.
        let (old, own) = (from.join("stash"), to.join("stash"));
        bring_pictures(&old, &own)?;
        bytes = at_home(bytes, &old.to_string_lossy(), &own.to_string_lossy(), open, seal);
    }
    let at = to.join(name);
    let theirs = read(&at)?.is_some_and(|b| b != bytes);
    let before = to.join(format!("{name}.before"));
    if theirs && !before.exists() {
        patiently(|| std::fs::rename(&at, &before))?;
    }
    patiently(|| write_atomic(&at, &bytes))?;
    Ok(theirs)
}
fn bring_pictures(from: &Path, to: &Path) -> Result<()> {
    let all = match std::fs::read_dir(from) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        all => all?,
    };
    for e in all {
        let e = e?;
        let (kind, at) = (e.file_type()?, to.join(e.file_name()));
        if kind.is_dir() {
            bring_pictures(&e.path(), &at)?;
        } else if kind.is_file() && !at.exists() && at.extension().is_none_or(|x| x != "tmp") {
            if let Some(b) = read(&e.path())? {
                patiently(|| write_atomic(&at, &b))?;
            }
        }
    }
    Ok(())
}
/// The list of copied things, with the pictures where they are now.
fn at_home(sealed: Vec<u8>, from: &str, to: &str, open: Open, seal: Seal) -> Vec<u8> {
    let list = open(sealed.clone()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    // What the original cannot read either comes as it is, and is kept as `.bad` when it is loaded.
    let Some(mut list) = list else { return sealed };
    let turn = |path: &mut Value| {
        let Value::String(p) = path else { return };
        let inside = p.get(..from.len()).is_some_and(|s| s.eq_ignore_ascii_case(from)) && p[from.len()..].starts_with(['\\', '/']);
        if inside {
            p.replace_range(..from.len(), to);
        }
    };
    let items = list.get_mut("items").and_then(Value::as_array_mut);
    for kind in items.into_iter().flatten().filter_map(|i| i.get_mut("kind")) {
        kind.get_mut("Image").into_iter().for_each(turn);
        kind.get_mut("Files").and_then(Value::as_array_mut).into_iter().flatten().for_each(turn);
    }
    serde_json::to_vec(&list).map_or(sealed, seal)
}

/// `None` if there is no such file, also when the original has just deleted it.
fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    patiently(|| match std::fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        b => b.map(Some),
    })
}
/// The original writes meanwhile, and a virus scanner looks at everything new, so a file can be busy for a moment.
fn patiently<T>(mut what: impl FnMut() -> Result<T>) -> Result<T> {
    for ms in [50, 150, 400] {
        if let Ok(t) = what() {
            return Ok(t);
        }
        std::thread::sleep(Duration::from_millis(ms));
    }
    what()
}

// Texts only this fork has. They name both programs, and are not in the language files, which come from the original.

fn say(en: &'static str, ko: &'static str) -> &'static str {
    if crate::i18n::language_code() == "ko" {
        ko
    } else {
        en
    }
}
pub fn close_it_first() -> &'static str {
    say(
        "Smooth is running. Mokabar takes the place of the same taskbar and uses the same keys, so the two cannot run together.\n\nPlease quit Smooth first, then start Mokabar again.",
        "Smooth가 실행 중입니다. Mokabar는 같은 작업 표시줄과 단축키를 사용하므로 두 프로그램을 함께 실행할 수 없습니다.\n\n먼저 Smooth를 종료한 뒤 Mokabar를 다시 실행해 주세요.",
    )
}
impl Brought {
    /// What the user has to know about it, if anything.
    pub fn news(&self) -> Option<String> {
        if !self.missing.is_empty() {
            let text = say(
                "Not all of your data could be copied from Smooth. This is still missing: {}\n\nSmooth still has it. Mokabar tries again when it starts the next time.",
                "Smooth의 데이터를 모두 복사하지 못했습니다. 아직 없는 항목: {}\n\n원본은 Smooth에 그대로 있습니다. Mokabar를 다음에 시작할 때 다시 복사합니다.",
            );
            return Some(text.replace("{}", &self.missing.join(", ")));
        }
        let text = say(
            "The rest of your data from Smooth is here now. What Mokabar had in its place is still in the data folder, in files that end in “.before”.",
            "Smooth의 나머지 데이터를 가져왔습니다. 그 자리에 있던 Mokabar의 데이터는 데이터 폴더에 “.before”로 끝나는 파일로 남아 있습니다.",
        );
        self.aside.then(|| text.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Not what the real ones do, but as strict: what is not sealed cannot be opened.
    const SEAL: Seal = |b| [b"sealed ", &b[..]].concat();
    const OPEN: Open = |b| b.strip_prefix(b"sealed ").map(<[u8]>::to_vec).ok_or(ErrorKind::InvalidData.into());

    struct Homes(PathBuf);
    impl Homes {
        fn new(name: &str) -> Homes {
            let dir = std::env::temp_dir().join(format!("mokabar-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Homes(dir)
        }
        fn from(&self) -> PathBuf {
            self.0.join("Smooth")
        }
        fn to(&self) -> PathBuf {
            self.0.join("Mokabar")
        }
        fn theirs(&self, name: &str, text: impl AsRef<[u8]>) {
            write_atomic(&self.from().join(name), text.as_ref()).unwrap();
        }
        fn ours(&self, name: &str) -> Option<String> {
            std::fs::read_to_string(self.to().join(name)).ok()
        }
        fn bring(&self) -> Option<Brought> {
            bring(&self.from(), &self.to(), OPEN, SEAL)
        }
        /// Every file of the original, and what is in it.
        fn original(&self) -> Vec<(PathBuf, Vec<u8>)> {
            fn all(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
                for p in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
                    if p.is_dir() {
                        all(&p, out);
                    } else {
                        out.push((p.clone(), std::fs::read(&p).unwrap()));
                    }
                }
            }
            let mut out = vec![];
            all(&self.from(), &mut out);
            out
        }
    }
    impl Drop for Homes {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_first_start_brings_what_the_user_keeps() {
        let h = Homes::new("first");
        assert_eq!(h.bring(), None, "there is no original");
        for f in ["config.toml", "todos.json", "events.json", "habits.json", "screen.json"] {
            h.theirs(f, f);
        }
        for f in ["update.json", "taskbar.txt", "crash.txt", "timer.json", "claude.json", "claude-line.txt", "config.toml.1.2.tmp", r"calendars\a.ics", r"stash\b\half.png.1.2.tmp"] {
            h.theirs(f, f);
        }
        h.theirs(r"stash\0a\Bild ü.png", "picture");
        let path = |home: PathBuf| home.join(r"stash\0a\Bild ü.png").to_string_lossy().into_owned();
        let list = |own: String| {
            serde_json::json!({"items": [{"id": 1, "kind": {"Image": own}}, {"id": 2, "kind": {"Files": [own, r"C:\Smooth\stash\x.png"]}}, {"id": 3, "kind": {"Text": path(h.from())}, "new": 1}], "next": 4}).to_string()
        };
        h.theirs("stash.json", SEAL(list(path(h.from())).into()));
        let before = h.original();

        assert_eq!(h.bring(), Some(Brought::default()));
        for f in ["config.toml", "todos.json", "events.json", "habits.json", "screen.json"] {
            assert_eq!(h.ours(f).as_deref(), Some(f));
        }
        assert_eq!(h.ours("stash.json").unwrap(), format!("sealed {}", list(path(h.to()))), "the pictures are ours, and a text stays what it was");
        assert_eq!(h.ours(r"stash\0a\Bild ü.png").as_deref(), Some("picture"));
        let mut there: Vec<_> = std::fs::read_dir(h.to()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        there.sort();
        assert_eq!(there, ["config.toml", "events.json", "habits.json", "screen.json", "stash", "stash.json", "todos.json"]);
        assert!(!h.to().join(r"stash\b").exists());
        assert_eq!(h.original(), before);

        h.theirs("todos.json", "newer");
        assert_eq!(h.bring(), None, "only once");
        assert_eq!(h.ours("todos.json").as_deref(), Some("todos.json"));
    }
    #[test]
    fn a_folder_of_ours_is_left_alone() {
        let h = Homes::new("own");
        h.theirs("config.toml", "theirs");
        write_atomic(&h.to().join("update.json"), b"{}").unwrap();
        assert_eq!(h.bring(), None);
        assert_eq!(h.ours("config.toml"), None);
    }
    #[test]
    fn what_could_not_be_copied_comes_with_the_next_start() {
        let h = Homes::new("again");
        h.theirs("config.toml", "theirs");
        h.theirs("todos.json", "todos");
        h.theirs(r"stash\0a\a.png", "picture");
        h.theirs("stash.json", SEAL(b"{}".to_vec()));
        // Nobody may read these.
        use std::os::windows::fs::OpenOptionsExt;
        let hold = |f: &str| std::fs::OpenOptions::new().read(true).share_mode(0).open(h.from().join(f)).unwrap();
        let held = [hold("config.toml"), hold(r"stash\0a\a.png")];
        let first = h.bring().unwrap();
        assert_eq!(first.missing, ["config.toml", "stash.json"]);
        assert!(first.news().unwrap().contains("config.toml, stash.json"));
        assert_eq!((h.ours("config.toml"), h.ours("stash.json"), h.ours("todos.json").as_deref()), (None, None, Some("todos")));

        // Meanwhile both go on.
        drop(held);
        h.theirs("todos.json", "newer");
        write_atomic(&h.to().join("config.toml"), b"ours").unwrap();
        write_atomic(&h.to().join("todos.json"), b"more todos").unwrap();
        let second = h.bring().unwrap();
        assert!(second.missing.is_empty() && second.aside && second.news().unwrap().contains(".before"));
        assert_eq!((h.ours("config.toml").as_deref(), h.ours("config.toml.before").as_deref()), (Some("theirs"), Some("ours")));
        assert_eq!(h.ours("todos.json").as_deref(), Some("more todos"), "that one had come already");
        assert_eq!((h.ours("stash.json").as_deref(), h.ours(r"stash\0a\a.png").as_deref()), (Some("sealed {}"), Some("picture")));
        assert_eq!(h.bring(), None);
    }
    #[test]
    fn a_copy_that_was_cut_short_goes_on() {
        let h = Homes::new("cut");
        h.theirs("config.toml", "theirs");
        // Before the first file was there, and after some of them.
        std::fs::create_dir_all(h.to()).unwrap();
        std::fs::write(h.to().join("from-smooth.json.1.0.tmp"), "[").unwrap();
        assert_eq!(h.bring(), Some(Brought::default()));
        assert_eq!(h.ours("config.toml").as_deref(), Some("theirs"));
        h.theirs("events.json", "events");
        h.theirs("taskbar.txt", "original");
        std::fs::write(h.to().join(PENDING), r#"["config.toml","events.json","taskbar.txt"]"#).unwrap();
        assert_eq!(h.bring(), Some(Brought::default()));
        assert_eq!(h.ours("taskbar.txt"), None);
        assert_eq!(h.ours("events.json").as_deref(), Some("events"));
        assert_eq!(h.bring(), None);
    }
    #[test]
    fn a_list_nobody_can_read_comes_as_it_is() {
        let h = Homes::new("unread");
        h.theirs("stash.json", "of another user");
        assert_eq!(h.bring(), Some(Brought::default()));
        assert_eq!(h.ours("stash.json").as_deref(), Some("of another user"));
    }
}
