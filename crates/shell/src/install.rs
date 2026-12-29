//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use smooth_core::i18n::{pair, tr};
use smooth_core::store::write_atomic;
use smooth_core::{APP, EXE};
use smooth_platform::{apps, original, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Mokabar";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
/// What the `Run` entry says.
fn command_line(exe: &Path) -> String {
    format!("\"{}\" --logon", exe.display())
}
fn user() -> String {
    let var = |k| std::env::var(k).unwrap_or_default();
    format!("{}\\{}", var("USERDOMAIN"), var("USERNAME"))
}
fn schtasks(args: &[&str]) -> bool {
    let mut c = Command::new(util::system("schtasks.exe"));
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
    c.status().is_ok_and(|s| s.success())
}
/// One task for each user of the computer, as their names share one list.
fn task_name() -> String {
    format!("{APP} at logon ({})", std::env::var("USERNAME").unwrap_or_default())
}
/// Make the logon task start `exe`. Without it the `Run` entry still does, only later.
fn make_task(exe: &Path) {
    let file = std::env::temp_dir().join(format!("smooth-logon-{}.xml", std::process::id()));
    let xml = smooth_core::logon::task_xml(&user(), &exe.to_string_lossy());
    // The Task Scheduler reads UTF-16.
    let bytes: Vec<u8> = std::iter::once(0xfeff).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    if std::fs::write(&file, bytes).is_ok() {
        schtasks(&["/create", "/f", "/tn", &task_name(), "/xml", &file.to_string_lossy()]);
        let _ = std::fs::remove_file(&file);
    }
}
fn delete_task() {
    schtasks(&["/delete", "/f", "/tn", &task_name()]);
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

/// Whether what stands there still starts something.
fn starts(entry: &str) -> bool {
    let there = |p: &str| Path::new(p).is_file();
    there(&smooth_core::removal::split(entry, there).0)
}
pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some_and(|e| starts(&e))
}
/// The copy that was to start with Windows is gone or lies elsewhere now: then it is this one. Another copy that is
/// still there was chosen, and stays. An entry of this copy from before gets its logon task, as does one whose task is gone.
pub fn mend_autostart() {
    let Some(entry) = util::reg_text(HKEY_CURRENT_USER, RUN, APP) else { return };
    let here = exe();
    let ours = entry.to_lowercase().contains(&here.to_string_lossy().to_lowercase());
    if ours || !starts(&entry) {
        let line = command_line(&here);
        let old = entry != line;
        if old {
            let _ = util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &line);
        }
        // Not worth waiting for. A task that is there may have been changed or switched off by its owner.
        std::thread::spawn(move || {
            if old || !schtasks(&["/query", "/tn", &task_name()]) {
                make_task(&here);
            }
        });
    }
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &command_line(&exe()))?;
        make_task(&exe());
        Ok(())
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        delete_task();
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\Mokabar")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Mokabar.lnk")
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smooth is still running")))
}

/// Whether this is the installed copy, and not one that runs from where it was downloaded to.
pub fn installed() -> bool {
    exe() == home().join(EXE)
}
/// Install from inside the running program. A second process does it, as this one has to leave for the installed copy.
pub fn begin() -> Done {
    Command::new(exe()).arg("--install").spawn().map(drop).map_err(wrong)
}
/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install() -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let (from, to) = (exe(), home().join(EXE));
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(home()).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
    }
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"))?;
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", "Mokabar contributors"),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &command_line(&to))?;
            make_task(&to);
        }
        let spawn = |flags: u32| Command::new(&to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn();
        let base = CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0;
        spawn(base | CREATE_BREAKAWAY_FROM_JOB.0).or_else(|_| spawn(base)).map_err(wrong)?;
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join(EXE);
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask(tr("Remove Smooth from this computer?"), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = home().join(EXE);
    call(Call::Quit);
    std::thread::sleep(Duration::from_millis(1500));
    taskbar::restore();
    if claude_undo().is_ok() {
        // Both were only there to give the status line back.
        let data = util::data_dir();
        for f in [earlier_line(&data), under_original(&data), before_us(&claude_settings())] {
            let _ = std::fs::remove_file(f);
        }
    }
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    crate::update::clean_beside(&to);
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("SMOOTH_HOME").is_none() && util::data_dir().exists();
    if ours && ask(tr("Delete your settings, notes and lists too?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    } else if ours {
        smooth_core::store::forget(&util::data_dir());
    }
    ask(tr("Smooth has been removed."), MB_OK | MB_ICONINFORMATION);
    if exe() == to {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        let line = format!("/C ping -n 4 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", to.display(), home().display());
        Command::new(util::system("cmd.exe")).raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

pub fn failed(e: &Error) {
    show(&e.message(), MB_ICONERROR);
}
/// Something the user has to know where there is no pill to say it.
pub fn tell(text: &str) {
    show(text, MB_ICONINFORMATION | MB_SETFOREGROUND);
}
fn show(text: &str, how: MESSAGEBOX_STYLE) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{text}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), MB_OK | how);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

/// Not the one of the original. So each of the two takes the line of the other for one the user had before, which keeps working
/// and comes back in the end.
pub const FLAG: &str = "--mokabar-statusline";
const FLAG_ORIGINAL: &str = "--claude-statusline";
/// Set for the line that was there before: if the original was connected after us, it would run us again, and we it.
const AGAIN: &str = "MOKABAR_STATUSLINE";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// Whose limits a status line tells. Who has several accounts gives each a folder of its own; the usual one is where every program is sent.
fn claude_account() -> String {
    let usual = util::reg_text(HKEY_CURRENT_USER, "Environment", "CLAUDE_CONFIG_DIR").map_or_else(|| folder("USERPROFILE", ".claude"), PathBuf::from);
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).filter(|d| *d != usual);
    dir.map_or(String::new(), |d| smooth_core::usage::claude_account(&d.to_string_lossy()))
}
/// How the settings of Claude Code were before Mokabar first changed them.
fn before_us(settings: &Path) -> PathBuf {
    settings.with_extension("json.before-mokabar")
}
/// The status line the user had before, which keeps working. Not with the name the original has for it: with `SMOOTH_HOME` both
/// can have the same folder, and the original would run itself without end.
fn earlier_line(data: &Path) -> PathBuf {
    data.join("claude-line-mokabar.txt")
}
/// The same of the original, only to be read.
fn line_under(original: &Path) -> PathBuf {
    original.join("claude-line.txt")
}
/// If that was the one of the original: what the user had before that one. The original may be removed one day, and forgets it then.
fn under_original(data: &Path) -> PathBuf {
    data.join("claude-line-before.txt")
}
fn text(p: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        t => t.map(Some).map_err(|e| e.to_string()),
    }
}
/// Whether to go past the original to what was there before it: it is gone, or it is the one that runs us.
fn past_original(line: &str, again: bool) -> bool {
    line.contains(FLAG_ORIGINAL) && (again || copy(line, FLAG_ORIGINAL).is_some_and(|p| !p.is_file()))
}
/// The status line to go back to, or to run.
fn earlier(data: &Path, again: bool) -> Result<Option<String>, String> {
    match text(&earlier_line(data))? {
        Some(l) if past_original(&l, again) => text(&under_original(data)),
        l => Ok(l.filter(|_| !again)),
    }
}
fn read_settings(p: &Path) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    match std::fs::read_to_string(p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(pair(tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(p: &Path, m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(p, (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
/// Connected, and to a copy of Mokabar that is still there: whoever moves or deletes it can connect again.
pub fn claude_ready() -> bool {
    read_settings(&claude_settings()).is_ok_and(|m| line_of(&m).is_some_and(|l| l.contains(FLAG) && copy(l, FLAG).is_none_or(|p| p.is_file())))
}
/// Which program a status line runs with this flag. `None` if that is not plain to see: whoever has put a command of their own around it knows better.
fn copy<'a>(line: &'a str, flag: &str) -> Option<&'a Path> {
    let before = line.split_once(flag)?.0.trim();
    let p = before.strip_prefix('"').and_then(|p| p.strip_suffix('"')).unwrap_or(before);
    (Path::new(p).is_absolute() && !p.contains('"') && p.matches(':').count() == 1).then_some(Path::new(p))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    connect(&claude_settings(), &util::data_dir(), &original::data_dir())
}
fn connect(p: &Path, data: &Path, original: &Path) -> Result<(), String> {
    let mut m = read_settings(p)?;
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => {
            let under = if c.contains(FLAG_ORIGINAL) { text(&line_under(original))? } else { None };
            match under {
                // It was connected after us once. What was under it is known already.
                Some(l) if l.contains(FLAG) => {}
                Some(l) => write_atomic(&under_original(data), l.as_bytes()).map_err(|e| e.to_string())?,
                None => drop(std::fs::remove_file(under_original(data))),
            }
            write_atomic(&earlier_line(data), c.as_bytes()).map_err(|e| e.to_string())?;
        }
        None => {
            for f in [earlier_line(data), under_original(data)] {
                let _ = std::fs::remove_file(f);
            }
        }
    }
    let copy = before_us(p);
    if p.exists() && !copy.exists() {
        std::fs::copy(p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(p, m)
}
/// Give the user their own status line back, and forget what Claude Code told.
pub fn claude_undo() -> Result<(), String> {
    let data = util::data_dir();
    for (_, f) in smooth_core::store::claude_files(&data) {
        let _ = std::fs::remove_file(f);
    }
    disconnect(&claude_settings(), &data)
}
fn disconnect(p: &Path, data: &Path) -> Result<(), String> {
    let mut m = read_settings(p)?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match earlier(data, false)? {
        Some(c) => m["statusLine"]["command"] = c.into(),
        None => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(p, m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    let file = crate::jobs::claude_file(&claude_account());
    if let Some(note) = smooth_core::usage::claude_note(&std::fs::read_to_string(&file).unwrap_or_default(), &json) {
        let _ = write_atomic(&file, note.as_bytes());
    }
    if let Ok(Some(line)) = earlier(&util::data_dir(), std::env::var_os(AGAIN).is_some()) {
        let mut c = if let Some(exe) = copy(&line, FLAG_ORIGINAL).filter(|_| line.trim_end().ends_with(FLAG_ORIGINAL)) {
            // Without a shell: PowerShell does not wait for a program that is not one of the console.
            let mut c = Command::new(exe);
            c.arg(FLAG_ORIGINAL);
            c
        } else {
            let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
            let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
            let mut c = Command::new(bash.unwrap_or_else(|| util::system(r"WindowsPowerShell\v1.0\powershell.exe").into()));
            c.args(args).arg(line);
            c
        };
        c.env(AGAIN, "1").stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let what = if ai.count == smooth_core::config::Count::Left { "left" } else { "used" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}% {what}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_that_the_copy_to_start_is_gone() {
        let here = std::env::current_exe().unwrap().display().to_string();
        assert!(starts(&format!("\"{here}\"")) && starts(&here) && starts(&format!("\"{here}\" --later")));
        for gone in [format!("\"{here}.gone.exe\""), String::new(), r#""C:\Nowhere\smooth.exe"#.into()] {
            assert!(!starts(&gone), "{gone}");
        }
    }
    /// The user's own line, the one of the original over it, and ours over both.
    #[test]
    fn the_line_of_the_original_and_of_the_user_come_back() {
        let dir = std::env::temp_dir().join(format!("mokabar-line-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (p, data, theirs) = (dir.join("settings.json"), dir.join("Mokabar"), dir.join("Smooth"));
        let line = || line_of(&read_settings(&p).unwrap()).map(String::from);
        let write = |f: &Path, t: &str| write_atomic(f, t.as_bytes()).unwrap();
        let smooth = std::env::current_exe().unwrap().display().to_string();
        let theirs_line = format!("\"{smooth}\" {FLAG_ORIGINAL}");
        let settings = |command: &str| serde_json::json!({"model": "x", "statusLine": {"type": "command", "command": command, "padding": 1}, "z": [1]}).to_string();
        write(&line_under(&theirs), "my own");
        write(&p, &settings(&theirs_line));
        let before: serde_json::Value = serde_json::from_str(&settings(&theirs_line)).unwrap();
        let now = || serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&p).unwrap()).unwrap();

        // Twice is the same as once.
        for _ in 0..2 {
            connect(&p, &data, &theirs).unwrap();
            assert!(line().unwrap().ends_with(FLAG) && !line().unwrap().contains(FLAG_ORIGINAL));
        }
        assert_eq!(earlier(&data, false).unwrap().as_ref(), Some(&theirs_line), "it still hears everything");
        assert_eq!(earlier(&data, true).unwrap().as_deref(), Some("my own"), "and not in circles");
        assert_eq!(text(&line_under(&theirs)).unwrap().as_deref(), Some("my own"));
        disconnect(&p, &data).unwrap();
        assert_eq!(now(), before);

        // The original is connected again while we are, and then we are.
        connect(&p, &data, &theirs).unwrap();
        write(&line_under(&theirs), &line().unwrap());
        write(&p, &settings(&theirs_line));
        disconnect(&p, &data).unwrap();
        assert_eq!(now(), before, "not ours to take away");
        connect(&p, &data, &theirs).unwrap();
        assert_eq!(earlier(&data, true).unwrap().as_deref(), Some("my own"));

        // The original is removed, and what it knew with it.
        write(&earlier_line(&data), &format!("C:/Nowhere/smooth.exe {FLAG_ORIGINAL}"));
        std::fs::remove_dir_all(&theirs).unwrap();
        disconnect(&p, &data).unwrap();
        assert_eq!(line().as_deref(), Some("my own"));

        // A line of the user alone, and none at all.
        connect(&p, &data, &theirs).unwrap();
        assert_eq!((earlier(&data, false).unwrap().as_deref(), under_original(&data).exists()), (Some("my own"), false));
        disconnect(&p, &data).unwrap();
        assert_eq!(line().as_deref(), Some("my own"));
        write(&p, "{\"model\": \"x\"}");
        connect(&p, &data, &theirs).unwrap();
        disconnect(&p, &data).unwrap();
        assert_eq!(now(), serde_json::json!({"model": "x"}));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn knows_which_copy_a_status_line_runs() {
        let copy = |line| copy(line, FLAG_ORIGINAL);
        assert_eq!(copy("C:/Apps/smooth.exe --claude-statusline"), Some(Path::new("C:/Apps/smooth.exe")));
        assert_eq!(copy("\"C:/My Apps/smooth.exe\" --claude-statusline"), Some(Path::new("C:/My Apps/smooth.exe")));
        for own in [
            "bash -c 'C:/Apps/smooth.exe --claude-statusline | head -1'",
            "& \"C:/Apps/smooth.exe\" --claude-statusline",
            "C:/wrap.exe C:/Apps/smooth.exe --claude-statusline",
            "~/smooth.exe --claude-statusline",
            "ccusage statusline",
        ] {
            assert_eq!(copy(own), None, "{own}");
        }
    }
}
