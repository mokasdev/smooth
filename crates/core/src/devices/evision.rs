//! Keyboards behind the receiver of Evision that calls itself "Wireless Gaming Keyboard", such as the Feker Alice80 and the WOBKEY
//! Rainy75. After `src/drivers/evision.rs` of BatteryHub v2.9 (<https://github.com/ferloom/Wireless-Device-Battery-Monitor>) by ferloom
//! and contributors, GPL-3.0-or-later, which names HaloBattery (MIT) as its source.
use super::Answer;

/// Many keyboards have the numbers of this receiver, and not all of them take the same questions.
pub const NAME: &str = "Wireless Gaming Keyboard";
/// What most of them understand and what the Rainy75 does, with the milliseconds the answer may take. A request that falls together
/// with a key can make that key repeat, so they are only sent while nobody types.
pub const ASK: [(&[u8], u64); 2] = [(&[4, 1, 0, 0x1a, 0], 2500), (&[4, 0x20, 0, 0x1a, 6], 15_000)];

/// The beginning comes back, by some first with nothing in it.
pub fn battery(ask: &[u8], r: &[u8]) -> Option<Answer> {
    match r {
        [a, b, c, d, _, 0, 0, _, percent @ 1..=100, state @ 0..=2, ..] if ask[..4] == [*a, *b, *c, *d] => Some(Answer::Level { percent: *percent, charging: *state != 0 }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let [most, rainy] = ASK.map(|(q, _)| q);
        assert_eq!(battery(most, &[4, 1, 0, 0x1a, 0, 0, 0, 0, 93, 0]), Some(Answer::Level { percent: 93, charging: false }));
        assert_eq!(battery(rainy, &[4, 0x20, 0, 0x1a, 0, 0, 0, 0, 81, 1]), Some(Answer::Level { percent: 81, charging: true }));
        assert_eq!(battery(rainy, &[4, 0x20, 0, 0x1a, 6, 0, 0, 0, 0, 0]), None, "only the question");
        assert_eq!(battery(most, &[4, 0x20, 0, 0x1a, 0, 0, 0, 0, 81, 1]), None, "to another one");
        assert_eq!(battery(most, &[4, 1, 0, 0x1a, 0, 0, 0, 0, 101, 0]), None);
        assert_eq!((battery(most, &[4, 1]), battery(most, &[])), (None, None));
    }
}
