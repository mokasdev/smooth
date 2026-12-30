//! Names that are typed by how they sound: `ㅋㅋㅇ` for 카카오톡, `weixin` or `wx` for 微信.
use std::sync::OnceLock;

/// What Korean syllables begin with, in the order of Unicode.
const INITIALS: [char; 19] = ['ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];

/// An input method makes one letter of two that can end a syllable together: `ㄱㅅ` arrives as `ㄳ`.
fn apart(c: char) -> (char, Option<char>) {
    match c {
        'ㄳ' => ('ㄱ', Some('ㅅ')),
        'ㄵ' => ('ㄴ', Some('ㅈ')),
        'ㄶ' => ('ㄴ', Some('ㅎ')),
        'ㄺ' => ('ㄹ', Some('ㄱ')),
        'ㄻ' => ('ㄹ', Some('ㅁ')),
        'ㄼ' => ('ㄹ', Some('ㅂ')),
        'ㄽ' => ('ㄹ', Some('ㅅ')),
        'ㄾ' => ('ㄹ', Some('ㅌ')),
        'ㄿ' => ('ㄹ', Some('ㅍ')),
        'ㅀ' => ('ㄹ', Some('ㅎ')),
        'ㅄ' => ('ㅂ', Some('ㅅ')),
        c => (c, None),
    }
}
fn initial(c: char) -> Option<char> {
    let n = (c as u32).checked_sub('가' as u32).filter(|_| c <= '힣')?;
    INITIALS.get(n as usize / 588).copied()
}

const FIRST: u32 = 0x4e00;
/// How each Chinese letter is read, without tones. `build.rs` packs what the `pinyin` crate knows.
struct Pinyin {
    /// All there are, and which of them belongs to each letter from `FIRST` on.
    readings: Vec<Vec<&'static str>>,
    letters: Vec<u16>,
}
/// Unpacked the first time somebody types Latin letters while there is such a name.
fn readings(c: char) -> &'static [&'static str] {
    static ALL: OnceLock<Option<Pinyin>> = OnceLock::new();
    let load = || {
        let all = miniz_oxide::inflate::decompress_to_vec(include_bytes!(concat!(env!("OUT_DIR"), "/pinyin"))).ok()?;
        let end = all.iter().position(|b| *b == 0)?;
        let text: &'static str = String::from_utf8(all[..end].to_vec()).ok()?.leak();
        Some(Pinyin { readings: text.split('\n').map(|r| r.split_whitespace().collect()).collect(), letters: all[end + 1..].as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect() })
    };
    let find = |all: &'static Pinyin| Some(all.readings.get(*all.letters.get((c as u32).checked_sub(FIRST)? as usize)? as usize)?.as_slice());
    if !han(c) {
        return &[];
    }
    ALL.get_or_init(load).as_ref().and_then(find).unwrap_or(&[])
}
fn han(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}

/// How well a word fits the sounds of a name, both as `search::plain` makes them. `start`: whether a word begins there.
/// Whatever is written as it was typed comes before all of this.
pub(crate) fn score(q: &[char], name: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let korean = q.iter().any(|c| ('ㄱ'..='ㅎ').contains(c));
    if korean && name.iter().any(|c| initial(*c).is_some()) {
        let q: Vec<char> = q.iter().flat_map(|c| [Some(apart(*c).0), apart(*c).1]).flatten().collect();
        // Nothing else is found by such letters, so it need not be careful.
        return place(name, start, q.len(), 3, |from| goes_on(&name[from..], &q)).map(|(worth, _)| 160 + worth);
    }
    if !korean && name.iter().any(|c| han(*c)) && q.len() < 64 && q.iter().all(char::is_ascii_alphanumeric) {
        // There is no v in it, so that is how ü is typed.
        let q: String = q.iter().map(|c| if *c == 'v' { 'u' } else { *c }).collect();
        let whole = place(name, start, q.len(), 2, |from| read(&name[from..], &q, false));
        return whole.max(place(name, start, q.len(), 2, |from| read(&name[from..], &q, true)).map(|(worth, _)| (worth, false))).map(|(worth, whole)| 71 + worth + whole as i32);
    }
    None
}
/// The best place it fits at: the beginning, that of a word, or any other letter if at least so many were typed.
fn place(name: &[char], start: &dyn Fn(usize) -> bool, typed: usize, inside: usize, fits: impl Fn(usize) -> bool) -> Option<(i32, bool)> {
    let worth = |i: usize| match i {
        0 => Some(6),
        i if start(i) => Some(3),
        i if typed >= inside && !name[i].is_ascii() => Some(0),
        _ => None,
    };
    (0..name.len()).filter(|i| name[*i].is_alphanumeric()).filter_map(|i| Some((worth(i)?, i))).filter(|(_, i)| fits(*i)).map(|(w, _)| (w, true)).max()
}
/// One letter for each syllable, or the syllable itself. Spaces need not be typed.
fn goes_on(name: &[char], q: &[char]) -> bool {
    let mut name = name.iter().filter(|c| c.is_alphanumeric());
    q.iter().all(|q| name.next().is_some_and(|c| c == q || initial(*c) == Some(*q)))
}
/// Reads the letters one after the other, the last one as far as it was typed. `short`: their first sounds are enough.
fn read(name: &[char], q: &str, short: bool) -> bool {
    // How much of `q` can be used up so far, one bit for each length.
    let mut used = 1u64;
    for c in name.iter().filter(|c| c.is_alphanumeric()) {
        let mut next = 0;
        for at in (0..q.len()).filter(|at| used >> at & 1 == 1) {
            let rest = &q[at..];
            if rest.starts_with(*c) {
                next |= 1 << (at + 1);
            }
            for r in readings(*c) {
                if r.starts_with(rest) {
                    return true;
                }
                if rest.starts_with(r) {
                    next |= 1 << (at + r.len());
                }
                if short && rest.starts_with(&r[..1]) {
                    next |= 1 << (at + 1);
                    // zh, ch and sh are one sound.
                    if r[1..].starts_with('h') && rest[1..].starts_with('h') {
                        next |= 1 << (at + 2);
                    }
                }
            }
        }
        if next >> q.len() & 1 == 1 {
            return true;
        }
        if next == 0 {
            return false;
        }
        used = next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{score, score_exact};

    #[test]
    fn korean_by_its_first_letters() {
        for (q, name) in [
            ("ㅋㅋㅇ", "카카오톡"),
            ("ㅋㅋㅇㅌ", "카카오톡"),
            ("ㅋ", "카카오톡"),
            ("카ㅋㅇ", "카카오톡"),
            ("ㄱㅅ", "검색"),
            ("ㄳ", "검색"),
            ("ㄱㅅㅊ", "검색 창"),
            ("ㄱㅅ ㅊ", "검색 창"),
            ("ㅍㅅㅌ", "Adobe 포토샵 스토어 편샵툴"),
            ("ㅎㄱ", "한글 2024"),
            ("ㅎㄱ20", "한글 2024"),
            ("ㄲㅇ", "꾸미기 까오"),
        ] {
            assert!(score(q, name).is_some_and(|s| s > 100), "{q} {name}");
        }
        for (q, name) in [("ㅋㅌ", "카카오톡"), ("ㅇㅌ", "카카오톡"), ("ㅋㅋㅇㅌㅋ", "카카오톡"), ("ㅋ", "Kakao"), ("ㅏ", "아이"), ("ㅋ", "파카")] {
            assert_eq!(score(q, name), None, "{q} {name}");
        }
        assert!(score("ㅋㅋㅇ", "카카오톡") > score("ㅋㅋㅇ", "내 카카오톡"));
        assert!(score("ㅋㅋㅇ", "내 카카오톡") > score("ㅋㅋㅇ", "내카카오톡"));
        assert_eq!(score_exact("ㅋㅋㅇ", "카카오톡"), None, "nothing is restarted by that");
    }
    #[test]
    fn chinese_by_its_sounds() {
        let (wechat, music) = ("微信", "QQ音乐");
        for (q, name) in [
            ("weixin", wechat),
            ("weix", wechat),
            ("wx", wechat),
            ("wxin", wechat),
            ("w", wechat),
            ("yinyue", music),
            ("yy", music),
            ("qqyy", music),
            ("qqyinyue", music),
            ("yinyue", "网易云音乐"),
            ("wyyyy", "网易云音乐"),
            ("zhs", "招商"),
            ("shezhi", "设置"),
            ("lvse", "绿色"),
            ("luse", "绿色"),
        ] {
            assert!(score(q, name).is_some_and(|s| (60..80).contains(&s)), "{q} {name}: {:?}", score(q, name));
        }
        for (q, name) in [("weixinn", wechat), ("xw", wechat), ("wy", wechat), ("x", wechat), ("yinle", "音 悦")] {
            assert_eq!(score(q, name), None, "{q} {name}");
        }
        assert!(score("weixin", wechat) > score("wx", wechat));
        assert_eq!(score_exact("weixin", wechat), None);
    }
    #[test]
    fn what_is_written_like_that_comes_first() {
        for (q, written, sounds) in [("wx", "WX Tools", "微信"), ("weixin", "My Weixin", "微信"), ("wiexin", "Weixin", "微信"), ("yy", "YY语音", "音乐"), ("ㅋㅋ", "ㅋㅋ 메모", "카카오톡")]
        {
            assert!(score(q, written) > score(q, sounds), "{q}");
        }
        assert!(score("weixin", "Weixin") == Some(1000 + 6 * 4 - 1), "as it was before");
    }
    #[test]
    fn every_letter_of_everyday_has_a_reading() {
        assert_eq!((readings('乐').contains(&"yue"), readings('乐').contains(&"le"), readings('绿').contains(&"lu")), (true, true, true));
        assert!(('\u{4e00}'..='\u{9fa5}').all(|c| readings(c).iter().all(|r| r.bytes().all(|b| b.is_ascii_lowercase()) && !r.is_empty())));
        assert!(('\u{4e00}'..='\u{9fa5}').filter(|c| readings(*c).is_empty()).count() < 20);
        assert!(readings('a').is_empty() && readings('가').is_empty());
    }
}
