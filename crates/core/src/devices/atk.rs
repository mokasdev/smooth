//! The ATK YOGO 75 Pro. After `src/drivers/atk_hub.rs` of BatteryHub v2.9 (<https://github.com/ferloom/Wireless-Device-Battery-Monitor>)
//! by ferloom and contributors, GPL-3.0-or-later.
use super::Answer;

/// Its own program sends the first one a moment before it asks. Both begin with the number of the report, 0.
pub const BEGIN: &[u8] = &[0, 0xaa, 0x10, 0, 0, 0, 1];
pub const BATTERY: &[u8] = &[0, 0xaa, 0x30, 0, 0, 0, 2];

/// Reads a report with its number in front.
pub fn battery(r: &[u8]) -> Option<Answer> {
    match r {
        [0, 0xaa, _, id, _, _, 2, 0, _, percent @ 1..=100, state, ..] if *id != 0xff => Some(Answer::Level { percent: *percent, charging: *state == 2 }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(battery(&[0, 0xaa, 0x30, 0, 0, 0, 2, 0, 0, 90, 2]), Some(Answer::Level { percent: 90, charging: true }));
        assert_eq!(battery(&[0, 0xaa, 0x30, 0, 0, 0, 2, 0, 0, 90, 1]), Some(Answer::Level { percent: 90, charging: false }));
        assert_eq!(battery(&[0, 0xaa, 0x10, 0, 0, 0, 1, 0, 0, 90, 2]), None, "the answer to the first one");
        assert_eq!(battery(&[0, 0xaa, 0x30, 0xff, 0, 0, 2, 0, 0, 90, 2]), None);
        for percent in [0, 101, 255] {
            assert_eq!(battery(&[0, 0xaa, 0x30, 0, 0, 0, 2, 0, 0, percent, 2]), None);
        }
        assert_eq!((battery(BATTERY), battery(&[])), (None, None));
    }
}
