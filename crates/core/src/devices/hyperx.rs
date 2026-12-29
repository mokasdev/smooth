//! The HyperX Cloud Alpha Wireless, as HeadsetControl (<https://github.com/Sapd/HeadsetControl>) knows it.
use super::Answer;

/// Whether the headphones are off, how much is left in them, and whether they charge.
pub const OFF: u8 = 3;
pub const LEVEL: u8 = 0x0b;
pub const CHARGING: u8 = 0x0c;

pub fn ask(what: u8) -> [u8; 3] {
    [0x21, 0xbb, what]
}
/// The answer comes back behind the same three bytes.
pub fn answer(what: u8, r: &[u8]) -> Option<u8> {
    match r {
        [0x21, 0xbb, w, v, ..] if *w == what => Some(*v),
        _ => None,
    }
}
pub fn battery(level: u8, charging: bool) -> Option<Answer> {
    (level <= 100).then_some(Answer::Level { percent: level, charging })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(ask(LEVEL), [0x21, 0xbb, 0x0b]);
        assert_eq!(answer(LEVEL, &[0x21, 0xbb, 0x0b, 87, 0]), Some(87));
        assert_eq!(answer(LEVEL, &[0x21, 0xbb, 0x0c, 1, 0]), None);
        assert_eq!(answer(LEVEL, &[0x21, 0xbb, 0x0b]), None);
        assert_eq!(battery(87, true), Some(Answer::Level { percent: 87, charging: true }));
        assert_eq!(battery(0xff, false), None);
    }
}
