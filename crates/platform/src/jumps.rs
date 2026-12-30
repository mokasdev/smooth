//! Reads the lists that programs hand to the taskbar for the menu of their button.
use crate::image::{self, Pixels};
use crate::util::{reg_u32, take};
use smooth_core::jumps::{asset, family, file_name, is_bare, is_local, name, resource_file, Group, Icon, Jump, Place};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;

/// `System.Title`.
const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };
/// The address of a picture inside of a package.
const LOGO: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 29 };

/// What the names in the lists stand for, as far as they were looked up.
static NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// What the program with that id offers; nothing if it never did. Names that have to be looked up first are for `names`,
/// unless that has been done.
pub fn read(id: &str) -> Vec<Group> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let file = std::path::Path::new(&dir).join(r"Microsoft\Windows\Recent\CustomDestinations").join(file_name(id));
    match std::fs::metadata(&file) {
        Ok(m) if m.len() < 4 << 20 => {
            let mut groups = std::fs::read(&file).map(|b| parse(&b, id)).unwrap_or_default();
            name(&mut groups, NAMES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default());
            groups
        }
        _ => vec![],
    }
}
/// The texts that such names stand for, empty for one that is nowhere. Takes a while: it can be in the resources of a package.
pub fn names(all: Vec<String>) -> HashMap<String, String> {
    let fixed = crate::stats::fixed();
    let look = |text: &str| {
        let text = match resource_file(text) {
            Some((before, file, behind)) => format!("{before}{}{behind}", place(file, &fixed)?),
            None => text.to_string(),
        };
        let mut b = [0u16; 1024];
        unsafe { SHLoadIndirectString(&HSTRING::from(text), &mut b, None) }.ok().map(|_| crate::util::text(&b))
    };
    let found: HashMap<String, String> = all.into_iter().map(|t| (look(&t).unwrap_or_default(), t)).map(|(name, t)| (t, name)).collect();
    let mut known = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_default();
    // Some programs make up new ones all the time.
    if known.len() > 500 {
        known.clear();
    }
    known.extend(found.clone());
    found
}
/// A file as a program wrote it down, if it is on a disk of this computer.
fn place(file: &str, fixed: &[char]) -> Option<String> {
    let mut b = [0u16; 1024];
    let n = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(file), Some(&mut b)) } as usize;
    let file = if (1..=b.len()).contains(&n) { crate::util::text(&b) } else { return None };
    let file = file.trim().trim_matches('"');
    if is_bare(file) {
        return Some(crate::util::system(file));
    }
    is_local(file, fixed).then(|| file.to_string())
}

/// The picture of a line. Slow, like everything that reads files.
pub fn icon(i: &Icon, px: i32, light: bool) -> Option<Pixels> {
    let fixed = crate::stats::fixed();
    let own = || match asset(i.path) {
        Some((at, way)) => image::load(&packaged(i.app, at, &way, &fixed)?.to_string_lossy(), px as u32).ok(),
        None => {
            let file = place(i.path, &fixed)?;
            // Browsers keep the pictures of sites in files that end with `.tmp`.
            let picture = || (i.index == 0).then(|| image::load(&file, px as u32).ok()).flatten();
            crate::apps::in_file(&HSTRING::from(&file), i.index, px).or_else(picture)
        }
    };
    let app = || family(i.app).and_then(|_| crate::apps::icon(i.app, px, light));
    let exe = || crate::apps::in_file(&HSTRING::from(place(i.exe, &fixed)?), 0, px);
    let p = image::trim(own().or_else(app).or_else(exe)?);
    // Many are drawn in one colour, for a menu that is always dark or always light.
    Some(if light { image::for_light(&p) } else { image::for_dark(&p) }.unwrap_or(p))
}
/// A picture in a package or its data. Whatever links there are on the way, it has to be in there in the end.
fn packaged(app: &str, at: Place, way: &str, fixed: &[char]) -> Option<PathBuf> {
    let family = family(app)?;
    let (root, file) = match at {
        Place::Package => crate::apps::package_file(app, way)?,
        Place::Data(state) => {
            let root = crate::util::local_dir().join("Packages").join(family).join(state);
            (root.clone(), root.join(way))
        }
    };
    let local = |p: &Path| p.to_str().is_some_and(|p| is_local(p, fixed));
    if !local(&root) || !local(&file) {
        return None;
    }
    let (root, real) = (root.canonicalize().ok()?, file.canonicalize().ok()?);
    (real.starts_with(&root) && real.is_file()).then_some(file)
}
/// The files Windows itself remembers for that program, the last one first. Takes a while.
pub fn recent(id: &str) -> Vec<String> {
    const MOST: u32 = 20;
    // "Show recently opened items" in the settings of Windows.
    if reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Start_TrackDocs") == Some(0) {
        return vec![];
    }
    let list = || -> Result<Vec<String>> {
        unsafe {
            let of: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
            of.SetAppID(&HSTRING::from(id))?;
            let all: IObjectArray = of.GetList(ADLT_RECENT, MOST)?;
            let path = |i| all.GetAt::<IShellItem>(i).and_then(|f| f.GetDisplayName(SIGDN_FILESYSPATH)).map(take);
            Ok((0..all.GetCount()?).filter_map(|i| path(i).ok()).collect())
        }
    };
    // Looking for one on the network or on a stick could wake something up.
    let fixed = crate::stats::fixed();
    let here = |f: &String| matches!(f.as_bytes(), [d, b':', b'\\', ..] if fixed.contains(&(d.to_ascii_uppercase() as char)));
    list().unwrap_or_default().into_iter().filter(|f| here(f) && Path::new(f).is_file()).collect()
}

struct Reader(IStream);
impl Reader {
    fn bytes(&self, b: &mut [u8]) -> Option<()> {
        let mut n = 0;
        unsafe { self.0.Read(b.as_mut_ptr() as _, b.len() as u32, Some(&mut n)) }.ok().ok()?;
        (n as usize == b.len()).then_some(())
    }
    fn u32(&self) -> Option<u32> {
        let mut b = [0; 4];
        self.bytes(&mut b)?;
        Some(u32::from_le_bytes(b))
    }
    fn text(&self) -> Option<String> {
        let mut n = [0; 2];
        self.bytes(&mut n)?;
        let mut b = vec![0; u16::from_le_bytes(n) as usize * 2];
        self.bytes(&mut b)?;
        Some(String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()))
    }
    /// A shortcut, after the class it is of. Any other class ends the reading: the file does not say how long things are,
    /// and it must not choose what gets loaded.
    fn link(&self, id: &str) -> Option<Jump> {
        let mut class = [0; 16];
        self.bytes(&mut class)?;
        let mut known = [0; 16];
        known[..4].copy_from_slice(&ShellLink.data1.to_le_bytes());
        known[4..6].copy_from_slice(&ShellLink.data2.to_le_bytes());
        known[6..8].copy_from_slice(&ShellLink.data3.to_le_bytes());
        known[8..].copy_from_slice(&ShellLink.data4);
        if class != known {
            return None;
        }
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            l.cast::<IPersistStream>().ok()?.Load(&self.0).ok()?;
            let about = l.cast::<IPropertyStore>().ok();
            let text = |key| about.as_ref().and_then(|s| s.GetValue(key).ok()).map(|v| v.to_string()).unwrap_or_default();
            let (mut exe, mut args, mut icon, mut index) = ([0u16; 1024], [0u16; 4096], [0u16; 1024], 0);
            let _ = l.GetPath(&mut exe, std::ptr::null_mut(), 0);
            let _ = l.GetArguments(&mut args);
            let _ = l.GetIconLocation(&mut icon, &mut index);
            // One that leads to no program is of no use here.
            let exe = crate::util::text(&exe);
            if exe.is_empty() {
                return Some(Jump::default());
            }
            let (logo, icon) = (text(&LOGO), crate::util::text(&icon));
            // A line that does not say which app it is for belongs to the one with the menu.
            let app = Some(text(&PKEY_AppUserModel_ID)).filter(|a| !a.is_empty()).unwrap_or(id.into());
            let icon = Icon { path: if icon.is_empty() { &logo } else { &icon }, index, app: &app, exe: &exe }.key();
            Some(Jump { label: text(&TITLE), exe, args: crate::util::text(&args), icon })
        }
    }
}

/// A version, how many groups there are, and each group with a kind, a title if it has one, and its shortcuts.
fn parse(b: &[u8], id: &str) -> Vec<Group> {
    let mut out = vec![];
    let Some(r) = (unsafe { SHCreateMemStream(Some(b)) }).map(Reader) else { return out };
    let mut groups = || -> Option<()> {
        let (version, n, _) = (r.u32()?, r.u32()?, r.u32()?);
        if version != 2 {
            return None;
        }
        for _ in 0..n {
            let kind = r.u32()?;
            let (title, n) = match kind {
                0 => (r.text()?, r.u32()?),
                // Recent or frequent files, which Windows keeps elsewhere.
                1 => (String::new(), r.u32().map(|_| 0)?),
                2 => (String::new(), r.u32()?),
                _ => return None,
            };
            let mut g = Group { title, tasks: kind == 2, jumps: vec![] };
            for _ in 0..n {
                let Some(j) = r.link(id) else {
                    out.push(g);
                    return None;
                };
                // Lines between tasks are shortcuts to nothing.
                if !j.exe.is_empty() {
                    g.jumps.push(j);
                }
            }
            out.push(g);
            r.u32().filter(|end| *end == 0xBABF_FBAB)?;
        }
        Some(())
    };
    groups();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::jumps::is_resource;
    #[test]
    fn reads_groups_of_shortcuts() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(w!(r"C:\Windows\explorer.exe")).unwrap();
            l.SetArguments(w!("--folder x")).unwrap();
            l.SetIconLocation(w!(r"%SystemRoot%\explorer.exe"), -101).unwrap();
            let s = l.cast::<IPropertyStore>().unwrap();
            s.SetValue(&TITLE, &"Project [SSH: box]".into()).unwrap();
            s.Commit().unwrap();
            let m = SHCreateMemStream(None).unwrap();
            l.cast::<IPersistStream>().unwrap().Save(&m, true).unwrap();
            let mut link = vec![0; 1 << 16];
            let mut n = 0;
            m.Seek(0, STREAM_SEEK_SET, None).unwrap();
            m.Read(link.as_mut_ptr() as _, link.len() as u32, Some(&mut n)).unwrap();
            link.truncate(n as usize);
            let class = [1, 0x14, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
            let u = |v: u32| v.to_le_bytes().to_vec();
            let end = u(0xBABF_FBAB);
            let title: Vec<u8> = "Recent".encode_utf16().flat_map(u16::to_le_bytes).collect();
            let file = [
                u(2),
                u(3),
                u(0),
                u(1),
                u(2),
                end.clone(),
                u(2),
                u(1),
                class.to_vec(),
                link.clone(),
                end.clone(),
                u(0),
                vec![6, 0],
                title,
                u(2),
                class.to_vec(),
                link.clone(),
                class.to_vec(),
                link,
                end,
            ]
            .concat();
            let exe = r"C:\Windows\explorer.exe";
            let icon = Icon { path: r"%SystemRoot%\explorer.exe", index: -101, app: "x", exe }.key();
            let j = Jump { label: "Project [SSH: box]".into(), exe: exe.into(), args: "--folder x".into(), icon };
            let want = [Group::default(), Group { title: String::new(), tasks: true, jumps: vec![j.clone()] }, Group { title: "Recent".into(), tasks: false, jumps: vec![j.clone(), j] }];
            assert_eq!(parse(&file, "x"), want);
            // Cut off anywhere it gives what came before, and never more.
            for n in 0..file.len() {
                assert!(parse(&file[..n], "x").len() <= 3);
            }
            let mut other = file;
            other[32] ^= 1;
            assert_eq!(parse(&other, "x"), [Group::default(), Group { tasks: true, ..Default::default() }]);
        }
    }
    #[test]
    fn names_come_from_files_of_this_computer() {
        let shell = r"@%SystemRoot%\system32\shell32.dll,-8964";
        let all = ["@shell32.dll,-8964", shell, r"@\\127.0.0.1\none\a.dll,-1", r"@..\a.dll,-1", "@{No.Such_1.0_x64__0?ms-resource://No.Such/Resources/Title}"];
        let found = names(all.map(String::from).to_vec());
        assert!(!found[shell].is_empty() && found[shell] == found[all[0]] && !is_resource(&found[shell]));
        assert!(all[2..].iter().all(|t| found[*t].is_empty()));
    }
    #[test]
    fn pictures_come_from_files_of_this_computer() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let exe = r"C:\Windows\explorer.exe";
        let load = |path: &str, index, exe: &str| icon(&Icon { path, index, app: "", exe }, 32, false);
        let explorer = load("", 0, exe);
        assert!(explorer.is_some());
        assert!(load(r"%SystemRoot%\system32\shell32.dll", -4, "").is_some() && load("shell32.dll", -4, "") != explorer);
        for path in [r"C:\none\a.png", r"\\127.0.0.1\none\a.ico", "ms-appx:///a.png", "ms-appx:///../a.png"] {
            assert_eq!(load(path, 0, exe), explorer, "{path}");
        }
        assert_eq!(load(r"\\127.0.0.1\none\a.ico", 0, r"\\127.0.0.1\none\a.exe"), None);
        let kind = crate::apps::kind_icon;
        assert!(kind(".txt").is_some() && kind("").is_some() && kind(".txt") != kind(".zip"));
    }
}
