//! Packs the languages. The `@` lines of each file stay as they are, because all of them are read to find the language of
//! Windows. The rest is squeezed, with the English texts apart: they are the same in every file.
//!
//! And packs how Chinese letters are read. As the crate has it, that would be half a megabyte of the program.
use pinyin::ToPinyinMulti;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::{env, fs};

fn squeeze(lines: &[&str]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(lines.join("\n").as_bytes(), 10)
}

fn texts(file: &str) -> impl Iterator<Item = (&str, &str)> {
    file.lines().filter(|l| !l.starts_with('@')).filter_map(|l| l.split_once(" = "))
}

/// All readings there are, one letter's on each line, then for each letter from U+4E00 on the number of its line.
fn readings() -> Vec<u8> {
    let mut lines = vec![String::new()];
    let mut known = HashMap::from([(String::new(), 0u16)]);
    let mut letters = vec![];
    for c in '\u{4e00}'..='\u{9fff}' {
        let mut all: Vec<String> = c.to_pinyin_multi().into_iter().flatten().map(|p| p.plain().replace('ü', "u")).filter(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_lowercase())).collect();
        all.sort();
        all.dedup();
        let line = all.join(" ");
        let n = *known.entry(line.clone()).or_insert_with(|| {
            lines.push(line);
            lines.len() as u16 - 1
        });
        letters.extend(n.to_le_bytes());
    }
    let mut out = lines.join("\n").into_bytes();
    out.push(0);
    out.extend(letters);
    miniz_oxide::deflate::compress_to_vec(&out, 10)
}

fn main() {
    println!("cargo:rerun-if-changed=src/lang");
    let out = env::var("OUT_DIR").expect("cargo says where to");
    let write = |name: String, what: &[u8]| fs::write(Path::new(&out).join(name), what).expect("the packed languages can be written");
    write("pinyin".into(), &readings());
    let mut files: Vec<_> = fs::read_dir("src/lang").expect("src/lang").flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
    files.sort();
    let files: Vec<_> = files.iter().map(|p| (p.file_stem().unwrap_or_default().to_string_lossy(), fs::read_to_string(p).expect("a language is UTF-8"))).collect();

    let mut keys = vec![];
    let mut seen = HashSet::new();
    for (_, all) in &files {
        keys.extend(texts(all).map(|(key, _)| key).filter(|k| seen.insert(*k)));
    }
    write("keys".into(), &squeeze(&keys));
    for (code, all) in &files {
        let head: Vec<_> = all.lines().take_while(|l| l.starts_with('@')).collect();
        write(format!("{code}.head"), head.join("\n").as_bytes());
        let own: HashMap<_, _> = texts(all).collect();
        // A text that is missing leaves its line empty. English has none at all.
        let lines: Vec<_> = keys.iter().map(|k| own.get(k).map_or("", |v| v.trim())).collect();
        write(format!("{code}.texts"), &if own.is_empty() { vec![] } else { squeeze(&lines) });
    }
}
