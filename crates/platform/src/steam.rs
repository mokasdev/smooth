use crate::{apps, files, util, Post};
use smooth_core::feeds::{steam_progress, vdf};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct SteamDownload {
    pub appid: String,
    pub name: String,
    pub progress: f32,
    pub done: u64,
    pub total: u64,
    pub paused: bool,
    pub cover: Option<String>,
    pub exe: Option<String>,
}

fn cover(root: &Path, id: &str) -> Option<String> {
    let cache = root.join("appcache/librarycache");
    let dir = cache.join(id);
    let nested = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
    std::iter::once(dir)
        .chain(nested)
        .flat_map(|p| ["header.jpg", "library_header.jpg", "capsule_231x87.jpg"].map(|name| p.join(name)))
        .chain([cache.join(format!("{id}_header.jpg"))])
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

fn downloads(libs: &[std::path::PathBuf]) -> Vec<SteamDownload> {
    let Some(root) = libs.first() else { return vec![] };
    let exe = root.join("steam.exe");
    let exe = exe.is_file().then(|| exe.to_string_lossy().into_owned());
    let mut list = vec![];
    let mut seen = std::collections::HashSet::new();
    for lib in libs {
        for file in std::fs::read_dir(lib.join("steamapps")).into_iter().flatten().flatten() {
            let name = file.file_name();
            let Some(id) = name.to_str().and_then(|n| n.strip_prefix("appmanifest_")?.strip_suffix(".acf")) else { continue };
            if id.parse::<u32>().is_err() || seen.contains(id) {
                continue;
            }
            let Some(text) = util::read(file.path()) else { continue };
            let Some((done, total, paused)) = steam_progress(&text) else { continue };
            let Some(name) = vdf(&text, "name").into_iter().next() else { continue };
            seen.insert(id.to_owned());
            list.push(SteamDownload { appid: id.to_owned(), name, progress: done as f32 / total as f32, done, total, paused, cover: cover(root, id), exe: exe.clone() });
        }
    }
    list.sort_by(|a, b| (a.paused, &a.name).cmp(&(b.paused, &b.name)));
    list
}

pub fn watch(post: Post<Vec<SteamDownload>>) -> Option<files::Watch> {
    let initial = post.clone();
    let mut last = None;
    files::watch_found(
        move || {
            let libs = apps::steam_libs();
            let logs = libs.first()?.join("logs");
            initial(downloads(&libs));
            Some(logs)
        },
        move |logs| {
            let stamp = std::fs::metadata(logs.join("content_log.txt")).ok().map(|m| (m.len(), m.modified().ok()));
            if stamp != last {
                last = stamp;
                post(downloads(&apps::steam_libs()));
            }
        },
    )
}
