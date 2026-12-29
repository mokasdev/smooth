//! The Razer BlackShark V2 Pro of 2020; later ones speak otherwise. The request and the reports in the tests were written down by
//! HaloBattery (<https://github.com/HeyOkay/HaloBattery>, MIT, © 2026 Halo Battery contributors) in `providers/blackshark2020.py`.
use super::Answer;

pub const NUMBER: u8 = 0xff;

/// The question as a feature report.
pub fn ask() -> [u8; 64] {
    let mut q = [0; 64];
    q[..9].copy_from_slice(&[NUMBER, 10, 0, 0xfd, 4, 18, 0xf1, 2, 5]);
    q
}

/// `None` as long as the headphones have not answered. The receiver then has their last report, under another beginning.
pub fn answer(r: &[u8]) -> Option<Answer> {
    if r.len() < 64 || r[..9] != [NUMBER, 15, 5, 0xfe, 18, 4, 31, 8, 5] {
        return None;
    }
    // Without a voltage they are not connected.
    if r[12..14] == [0, 0] {
        return Some(Answer::Silent);
    }
    match (r[11], r[14]) {
        // On the cable the number stays at 80 until they are full.
        (9, _) => Some(Answer::Charging),
        (1 | 2 | 3 | 6, percent @ 0..=100) => Some(Answer::Level { percent, charging: false }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(b: [u8; 16]) -> Option<Answer> {
        let mut r = [0; 64];
        r[..16].copy_from_slice(&b);
        answer(&r)
    }
    fn level(percent: u8) -> Option<Answer> {
        Some(Answer::Level { percent, charging: false })
    }

    #[test]
    fn reports_of_the_headphones() {
        assert_eq!(says([0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5, 3, 5, 1, 0x0e, 0xc0, 0x50, 0]), level(80));
        assert_eq!(says([0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5, 3, 5, 2, 0x0e, 0x08, 0x1e, 0]), level(30));
        assert_eq!(says([0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5, 3, 5, 3, 0x0d, 0xa0, 0x0a, 0]), level(10));
        assert_eq!(says([0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5, 6, 5, 6, 0x10, 0x88, 0x64, 0]), level(100), "full, on the cable");
        assert_eq!(says([0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5, 5, 3, 9, 0x10, 0x80, 0x50, 0]), Some(Answer::Charging));
        assert_eq!(says([0xff, 1, 0, 0xfe, 18, 4, 31, 8, 5, 5, 3, 9, 0x10, 0x88, 0x50, 0]), None, "off, with their last report");
    }
    #[test]
    fn what_is_not_an_answer() {
        assert_eq!(says([0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5, 3, 5, 1, 0, 0, 0x50, 0]), Some(Answer::Silent));
        assert_eq!(says([0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5, 3, 5, 1, 0x0e, 0xc0, 101, 0]), None);
        assert_eq!(says([0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5, 3, 5, 0xff, 0x0e, 0xc0, 0x50, 0]), None);
        assert_eq!((answer(&ask()), answer(&[0xff])), (None, None));
    }
}
