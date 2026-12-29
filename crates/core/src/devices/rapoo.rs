//! The Rapoo MT760, whose receiver tells the level every three seconds while the mouse moves, and is never asked. After
//! `src/drivers/rapoo.rs` of BatteryHub v2.9 (<https://github.com/ferloom/Wireless-Device-Battery-Monitor>) by ferloom and
//! contributors, GPL-3.0-or-later.
use super::Answer;

pub fn battery(r: &[u8]) -> Option<Answer> {
    match r {
        [0xbb, 0xb0, _, _, _, state, percent @ 1..=100] => Some(Answer::Level { percent: *percent, charging: state & 2 != 0 }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        // As a mouse sent it.
        assert_eq!(battery(&[0xbb, 0xb0, 1, 0x40, 6, 1, 0x55]), Some(Answer::Level { percent: 85, charging: false }));
        assert_eq!(battery(&[0xbb, 0xb0, 1, 0x40, 6, 2, 100]), Some(Answer::Level { percent: 100, charging: true }));
        for percent in [0, 101, 255] {
            assert_eq!(battery(&[0xbb, 0xb0, 1, 0x40, 6, 1, percent]), None);
        }
        assert_eq!((battery(&[0xbb, 0xb0]), battery(&[])), (None, None));
    }
}
