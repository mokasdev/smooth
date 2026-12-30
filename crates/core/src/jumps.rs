//! What programs offer in the menu of their button on the taskbar: recent folders, sites, things to do.
//!
//! The names and pictures in there are whatever the program wrote down, so where they lead is checked here before anybody looks.
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Jump {
    pub label: String,
    /// Empty for a file that the program itself opens.
    pub exe: String,
    pub args: String,
    /// What its picture is asked for with, or empty: see `Icon` and `kind`.
    pub icon: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    /// What the program can do, which stays the same. The others are places and files.
    pub tasks: bool,
    pub jumps: Vec<Jump>,
}

/// Windows names the file of a program after the CRC-64 of its id in capitals.
pub fn file_name(id: &str) -> String {
    let mut c = u64::MAX;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        c ^= b as u64;
        for _ in 0..8 {
            c = if c & 1 == 1 { c >> 1 ^ 0x92C6_4265_D321_39A4 } else { c >> 1 };
        }
    }
    format!("{c:x}.customDestinations-ms")
}

/// Does the program list anything recent itself? Many only have tasks and leave the files to Windows.
pub fn has_recent(groups: &[Group]) -> bool {
    groups.iter().any(|g| !g.tasks && g.jumps.iter().any(|j| !j.label.is_empty()))
}
/// Files as lines of a menu, by their names. Where two have the same one, the folder tells them apart.
pub fn documents(files: Vec<String>) -> Vec<Jump> {
    let names: Vec<_> = files.iter().map(|f| f.rsplit('\\').next().unwrap_or_default().to_string()).collect();
    let twice = |n: &str| names.iter().filter(|x| x.eq_ignore_ascii_case(n)).count() > 1;
    let label = |n: &str, f: &str| if twice(n) { format!("{n} — {}", f[..f.len() - n.len()].trim_end_matches('\\')) } else { n.to_string() };
    files.iter().zip(&names).map(|(f, n)| Jump { label: label(n, f), exe: String::new(), args: f.clone(), icon: kind(f) }).collect()
}

/// What fits in a menu: the program's own order, no more than `most` in all, without `known`, which the menu has already.
/// Its tasks are few, so they come before a long list of files takes all the room.
pub fn fit(groups: &[Group], most: usize, known: &[&str]) -> Vec<Group> {
    let mut left = most;
    let mut take = |g: &Group| {
        let fresh = g.jumps.iter().filter(|j| !(j.label.is_empty() || is_resource(&j.label) || g.tasks && known.iter().any(|k| k.to_lowercase() == j.label.to_lowercase())));
        let jumps: Vec<_> = fresh.take(left).cloned().collect();
        left -= jumps.len();
        Group { title: if is_resource(&g.title) { String::new() } else { g.title.clone() }, tasks: g.tasks, jumps }
    };
    let tasks: Vec<_> = groups.iter().map(|g| g.tasks.then(|| take(g))).collect();
    let mut out: Vec<Group> = groups.iter().zip(tasks).map(|(g, t)| t.unwrap_or_else(|| take(g))).collect();
    out.retain(|g| !g.jumps.is_empty());
    out
}

/// A text that only says where the real one is: `@shell32.dll,-8964`, `@{Package?ms-resource://…}`. A name may begin with `@`, too.
pub fn is_resource(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('@') else { return false };
    if let Some(inner) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
        return inner.contains("?ms-resource:");
    }
    rest.rsplit_once(",-").is_some_and(|(file, id)| {
        let id = id.split(';').next().unwrap_or_default();
        !file.is_empty() && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
    })
}
/// Which file such a text is in, with what stands around it. Nothing when it is the name of a package.
pub fn resource_file(text: &str) -> Option<(&str, &str, &str)> {
    let rest = text.strip_prefix('@')?;
    if let Some(inner) = rest.strip_prefix('{') {
        let (from, _) = inner.split_once('?')?;
        return from.contains(['\\', '/', ':']).then(|| ("@{", from, &inner[from.len()..]));
    }
    let (file, _) = rest.rsplit_once(",-")?;
    Some(("@", file, &rest[file.len()..]))
}
/// All the texts in these groups that still have to be looked up.
pub fn resources(groups: &[Group]) -> Vec<String> {
    let all = groups.iter().flat_map(|g| std::iter::once(&g.title).chain(g.jumps.iter().map(|j| &j.label)));
    let mut out: Vec<String> = all.filter(|t| is_resource(t)).cloned().collect();
    out.sort();
    out.dedup();
    out
}
/// Puts the texts that were found in their places. One that is nowhere is empty, and its line is left out.
pub fn name(groups: &mut [Group], names: &HashMap<String, String>) {
    for text in groups.iter_mut().flat_map(|g| std::iter::once(&mut g.title).chain(g.jumps.iter_mut().map(|j| &mut j.label))) {
        if let Some(name) = names.get(text.as_str()) {
            *text = name.clone();
        }
    }
}

/// Whether looking for that file could neither reach into a network nor wake up a stick. `fixed`: the letters of the built-in disks.
pub fn is_local(path: &str, fixed: &[char]) -> bool {
    matches!(path.as_bytes(), [d, b':', b'\\', ..] if fixed.contains(&(d.to_ascii_uppercase() as char)))
}
/// A file named without a folder is one of Windows, such as `shell32.dll`.
pub fn is_bare(file: &str) -> bool {
    !file.is_empty() && !file.starts_with('.') && file.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c))
}

const ICON: &str = "jump:";
const KIND: &str = "kind:";
/// Where the picture of a line is. Tried in this order: `path`, the app, its program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Icon<'a> {
    /// A picture, a program or a library, or an address inside of the app's package. As the program wrote it.
    pub path: &'a str,
    pub index: i32,
    /// The id of an app with a package.
    pub app: &'a str,
    pub exe: &'a str,
}
impl<'a> Icon<'a> {
    /// No path has the sign between them in it.
    pub fn key(&self) -> String {
        format!("{ICON}{}|{}|{}|{}", self.index, self.path, self.app, self.exe)
    }
    pub fn read(key: &'a str) -> Option<Icon<'a>> {
        let mut parts = key.strip_prefix(ICON)?.splitn(4, '|');
        let index = parts.next()?.parse().ok()?;
        Some(Icon { index, path: parts.next()?, app: parts.next()?, exe: parts.next()? })
    }
}
/// The key for the picture all files of that kind have. The file itself is not looked at.
pub fn kind(file: &str) -> String {
    let name = file.rsplit('\\').next().unwrap_or_default();
    format!("{KIND}{}", name.rfind('.').map_or(String::new(), |i| name[i..].to_lowercase()))
}
pub fn read_kind(key: &str) -> Option<&str> {
    key.strip_prefix(KIND)
}

/// Where the pictures of a package may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Among what was installed.
    Package,
    /// In a folder of its data, by the name that has.
    Data(&'static str),
}
/// `ms-appx:///Assets/a.png` and `ms-appdata:///local/a.png` as a place and the way from there, which never leads out of it.
pub fn asset(address: &str) -> Option<(Place, String)> {
    let (scheme, rest) = address.trim().split_once("://")?;
    let rest = decode(rest.strip_prefix('/')?)?;
    let (place, way) = match scheme.to_ascii_lowercase().as_str() {
        "ms-appx" => (Place::Package, rest.as_str()),
        "ms-appdata" => {
            let (state, way) = rest.split_once('/')?;
            let state = match state.to_ascii_lowercase().as_str() {
                "local" => "LocalState",
                "roaming" => "RoamingState",
                "temp" => "TempState",
                _ => return None,
            };
            (Place::Data(state), way)
        }
        _ => return None,
    };
    let parts: Vec<&str> = way.split(['/', '\\']).collect();
    // Windows drops points and spaces at the end of a name, so `.. ` is another way of writing `..`.
    let fine = |p: &&str| !p.trim_end_matches(['.', ' ']).is_empty() && !p.contains(|c: char| c.is_control() || ":*?\"<>|".contains(c));
    parts.iter().all(fine).then(|| (place, parts.join("\\")))
}
fn decode(s: &str) -> Option<String> {
    let mut out = vec![];
    let mut rest = s.as_bytes();
    while let [first, more @ ..] = rest {
        rest = more;
        if *first != b'%' {
            out.push(*first);
            continue;
        }
        let hex = more.get(..2).and_then(|h| std::str::from_utf8(h).ok()).filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        out.push(u8::from_str_radix(hex, 16).ok()?);
        rest = &more[2..];
    }
    String::from_utf8(out).ok()
}
/// The family of a package by the id of one of its apps, if it can be the name of a folder.
pub fn family(app: &str) -> Option<&str> {
    let (family, name) = app.split_once('!')?;
    (!name.is_empty() && !family.is_empty() && !family.starts_with('.') && family.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))).then_some(family)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_are_named_like_windows_does() {
        assert_eq!(file_name("Microsoft.VisualStudioCode"), "1ced32d74a95c7bc.customDestinations-ms");
        assert_eq!(file_name("chrome"), "5d696d521de238c3.customDestinations-ms");
    }
    #[test]
    fn a_menu_takes_what_fits() {
        let g = |title: &str, labels: &[&str]| Group { title: title.into(), tasks: title.is_empty(), jumps: labels.iter().map(|l| Jump { label: l.to_string(), ..Default::default() }).collect() };
        let all = [g("", &["New Window", "Agents"]), g("Recent", &["a", "", "New window", "b", "c"]), g("More", &["d"])];
        assert_eq!(fit(&all, 4, &["New window"]), [g("", &["Agents"]), g("Recent", &["a", "New window", "b"])]);
        assert_eq!(fit(&all, 0, &[]), []);
        assert_eq!(fit(&[all[1].clone(), all[0].clone()], 3, &[]), [g("Recent", &["a"]), all[0].clone()]);
        assert!(has_recent(&all) && !has_recent(&[all[0].clone(), g("Recent", &[""])]));
        // One whose title nobody knows does not become the tasks.
        let nameless = Group { tasks: false, ..g("", &["New window"]) };
        assert!(has_recent(std::slice::from_ref(&nameless)));
        assert_eq!(fit(std::slice::from_ref(&nameless), 4, &["New window"]), [nameless]);
    }
    #[test]
    fn names_are_looked_up_and_never_shown_raw() {
        let (title, label) = ("@{Phone_1.0_x64__8we?ms-resource://Phone/Resources/Title}", r"@%SystemRoot%\system32\shell32.dll,-8964;v2");
        assert!([title, label, "@shell32.dll,-1"].iter().all(|t| is_resource(t)));
        assert!(!["@types/react", "@{x}", "@shell32.dll,-abc", "@,-1", "a@b", "@", ""].iter().any(|t| is_resource(t)));
        let mut all = [Group { title: title.into(), tasks: false, jumps: [label, "@types/react", "@gone.dll,-1"].map(|l| Jump { label: l.into(), ..Default::default() }).to_vec() }];
        let shown = |all: &[Group]| fit(all, 9, &[]).iter().map(|g| (g.title.clone(), g.jumps.iter().map(|j| j.label.clone()).collect::<Vec<_>>())).collect::<Vec<_>>();
        assert_eq!(shown(&all), [(String::new(), vec!["@types/react".into()])]);
        assert_eq!(resources(&all).len(), 3);
        name(&mut all, &HashMap::from([(title.into(), "Phone".into()), (label.into(), "Bin".into()), ("@gone.dll,-1".into(), String::new())]));
        assert_eq!(shown(&all), [("Phone".into(), vec!["Bin".into(), "@types/react".into()])]);
        assert!(resources(&all).is_empty());
        assert_eq!(resource_file(label), Some(("@", r"%SystemRoot%\system32\shell32.dll", ",-8964;v2")));
        assert_eq!(resource_file(title), None);
        assert_eq!(resource_file(r"@{\\server\a.pri?ms-resource://x/y}"), Some(("@{", r"\\server\a.pri", "?ms-resource://x/y}")));
    }
    #[test]
    fn only_what_is_on_this_computer_is_looked_at() {
        let fixed = ['C', 'D'];
        assert!([r"C:\a.ico", r"d:\b\c.dll"].iter().all(|p| is_local(p, &fixed)));
        assert!(![r"\\server\a.ico", "//server/a.ico", r"\\?\UNC\s\a.ico", r"E:\a.ico", "C:a.ico", r"a\b.ico", r"\a.ico", "C:/a.ico", ""].iter().any(|p| is_local(p, &fixed)));
        assert!(is_bare("shell32.dll") && ![r"a\b.dll", "..", "c:x.dll", "", "a/b"].iter().any(|f| is_bare(f)));
    }
    #[test]
    fn pictures_of_a_package_stay_in_it() {
        assert_eq!(asset("ms-appx:///Assets/My%20Logo.png"), Some((Place::Package, r"Assets\My Logo.png".into())));
        assert_eq!(asset("MS-AppData:///local/Faces/1.png"), Some((Place::Data("LocalState"), r"Faces\1.png".into())));
        for bad in [
            "ms-appx:///../x.png",
            "ms-appx:///a/%2e%2e/x.png",
            "ms-appx:///a%5C..%5Cx.png",
            "ms-appx:///a/.. /x.png",
            "ms-appx:////server/x.png",
            "ms-appx://other/x.png",
            "ms-appx:///C:/x.png",
            "ms-appx:///a%zz.png",
            "ms-appx:///",
            "ms-appdata:///secret/x.png",
            "ms-appdata:///local",
            "http:///x.png",
            r"C:\x.png",
        ] {
            assert_eq!(asset(bad), None, "{bad}");
        }
        assert_eq!(family("Phone_8wekyb3d8bbwe!App"), Some("Phone_8wekyb3d8bbwe"));
        assert!([r"..\x!App", "..!App", "a/b!App", "Code", "!App", "a!"].iter().all(|a| family(a).is_none()));
    }
    #[test]
    fn a_picture_is_asked_for_by_one_text() {
        let icon = Icon { path: r"C:\a,1\b.dll", index: -217, app: "", exe: r"C:\b.exe" };
        assert_eq!(Icon::read(&icon.key()), Some(icon));
        assert_eq!([kind(r"C:\a.b\Letter.TXT"), kind(r"C:\a.b\Makefile")], ["kind:.txt", "kind:"]);
        assert_eq!((read_kind("kind:.txt"), read_kind("jump:0|||"), Icon::read("kind:.txt")), (Some(".txt"), None, None));
    }
    #[test]
    fn files_with_the_same_name_say_where_they_are() {
        let files = [r"D:\My work\画板.slnx", r"C:\One\Demo.sln", r"C:\Two\DEMO.sln"].map(String::from);
        let all = documents(files.to_vec());
        assert_eq!(all.iter().map(|j| j.label.as_str()).collect::<Vec<_>>(), ["画板.slnx", r"Demo.sln — C:\One", r"DEMO.sln — C:\Two"]);
        assert!(all.iter().zip(&files).all(|(j, f)| j.exe.is_empty() && j.args == *f && j.icon == kind(f)));
    }
}
