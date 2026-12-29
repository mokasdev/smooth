//! The Keychron M5, on its cable and behind its receiver, which other mice of Keychron can have too.
use super::Answer;

/// Which mice the receiver has, and what is left in the one that is connected.
pub const PAIRED: &[u8] = &[0xb5, 3];
pub const BATTERY: &[u8] = &[0xb3, 6];
const M5: [u16; 2] = [0xd048, 0xd068];

/// Is it an M5 that the receiver talks to, or has it none but a sleeping one? `None` if the report is about something else.
pub fn paired(r: &[u8]) -> Option<Mouse> {
    if r.len() < 18 || r[..2] != PAIRED[..] {
        return None;
    }
    let slots = || r[3..18].chunks(5).map(|s| (M5.contains(&u16::from_le_bytes([s[2], s[3]])), s[4] == 1));
    Some(match slots().find(|(_, connected)| *connected) {
        Some((true, _)) => Mouse::Here,
        None if slots().any(|(m5, _)| m5) => Mouse::Asleep,
        _ => Mouse::Another,
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Here,
    Asleep,
    Another,
}

pub fn battery(r: &[u8]) -> Option<Answer> {
    match r {
        [0xb4, 6, ..] if r.len() > 20 && r[20] & 0x7f <= 100 => Some(Answer::Level { percent: r[20] & 0x7f, charging: r[20] & 0x80 != 0 }),
        // The receiver cannot reach it: it sleeps, or is on its cable.
        [0xb6, 0xe4, _, 6, ..] => Some(Answer::Silent),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let mut r = [0; 64];
        (r[0], r[1], r[20]) = (0xb4, 6, 61);
        assert_eq!(battery(&r), Some(Answer::Level { percent: 61, charging: false }));
        r[20] = 0x80 | 77;
        assert_eq!(battery(&r), Some(Answer::Level { percent: 77, charging: true }));
        r[20] = 0x7f;
        assert_eq!(battery(&r), None);
        assert_eq!(battery(&[0xb6, 0xe4, 2, 6, 0]), Some(Answer::Silent));
        assert_eq!((battery(&[0xb4]), battery(&[])), (None, None));
    }
    #[test]
    fn only_an_m5_is_asked() {
        let mut r = [0xb5, 3, 0, 0, 0, 0, 0, 0, 0x34, 0x34, 0x48, 0xd0, 1, 0, 0, 0, 0, 0];
        assert_eq!(paired(&r), Some(Mouse::Here));
        r[12] = 0;
        assert_eq!(paired(&r), Some(Mouse::Asleep));
        // Another one is in use.
        r[13..].copy_from_slice(&[0x34, 0x34, 0x49, 0xd0, 1]);
        assert_eq!(paired(&r), Some(Mouse::Another));
        assert_eq!((paired(&r[..9]), paired(&[0xb4; 64])), (None, None));
    }
}
