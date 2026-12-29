//! Devices behind a receiver of Logitech, by HID++ 2.0, and the headset that speaks the newer "Centurion". What the numbers mean is
//! known from Solaar (<https://github.com/pwr-Solaar/Solaar>) and HeadsetControl (<https://github.com/Sapd/HeadsetControl>).
use super::Answer;
use crate::bluetooth::DeviceKind;

/// How many devices a receiver can have.
pub const PLACES: std::ops::RangeInclusive<u8> = 1..=6;
/// The feature every device has at 0: it says where the others are.
pub const ROOT: u8 = 0;
/// What it is called and what kind it is.
pub const NAME: u16 = 0x0005;
/// The ways to tell about the battery, best first.
pub const BATTERIES: [u16; 2] = [UNIFIED, STATUS];
const UNIFIED: u16 = 0x1004;
const STATUS: u16 = 0x1000;

/// A question in the long form. `number` is ours, so that an answer is not taken for one to another question: a device that
/// wakes up answers late, and other programs ask things too. Those of Logitech keep below 8.
pub fn ask(place: u8, feature: u8, call: u8, number: u8, with: &[u8]) -> [u8; 20] {
    let mut q = [0; 20];
    q[..4].copy_from_slice(&[0x11, place, feature, call << 4 | 8 | number & 7]);
    q[4..4 + with.len()].copy_from_slice(with);
    q
}
/// What a report says to that. `Some(None)` is a no, by the device or by the receiver, which says it for a place where nobody is.
pub fn answer<'a>(q: &[u8; 20], r: &'a [u8]) -> Option<Option<&'a [u8]>> {
    let (id, rest) = (*r.first()?, r.get(1..5)?);
    if !matches!(id, 0x10 | 0x11) || rest[0] != q[1] {
        return None;
    }
    match rest[1] {
        0x8f | 0xff if rest[2..4] == q[2..4] => Some(None),
        _ if rest[1..3] == q[2..4] => Some(Some(&r[4..])),
        _ => None,
    }
}

/// Which function of a feature tells the level.
pub fn call(battery: u16) -> u8 {
    (battery == UNIFIED) as u8
}
pub fn battery(feature: u16, a: &[u8]) -> Option<Answer> {
    let &[percent, second, state, ..] = a else { return None };
    match feature {
        UNIFIED => {
            let charging = (1..=3).contains(&state);
            if (1..=100).contains(&percent) {
                return Some(Answer::Level { percent, charging });
            }
            // It does not know percents, only how good it is.
            let (_, percent) = *[(8, 100), (4, 60), (2, 20), (1, 5)].iter().find(|s| second & s.0 != 0)?;
            Some(Answer::Step { percent, charging })
        }
        STATUS => match (percent, state) {
            (1..=100, _) => Some(Answer::Level { percent, charging: (1..=4).contains(&state) }),
            (0, 3) => Some(Answer::Level { percent: 100, charging: true }),
            (0, 1 | 2 | 4) => Some(Answer::Charging),
            _ => None,
        },
        _ => None,
    }
}
pub fn kind(n: u8) -> DeviceKind {
    match n {
        0 | 2 => DeviceKind::Keyboard,
        3..=5 => DeviceKind::Mouse,
        8 => DeviceKind::Headphones,
        11 | 12 => DeviceKind::Gamepad,
        _ => DeviceKind::Other,
    }
}

/// The question about the battery of a G PRO X 2 LIGHTSPEED. The receiver hands it on, so there is a message in the message:
/// report, length, flags, the part that hands on, its function, the length of what is inside, and that is feature 4.
pub const HEADSET: [u8; 10] = [0x51, 8, 0, 3, 0x1a, 0, 3, 0, 4, 0x0a];
/// What a report says to that; most are about something else, such as that the question was handed on.
pub fn headset(r: &[u8]) -> Option<Answer> {
    if r.len() < 13 || r[0] != 0x51 || r[3] != 3 {
        return None;
    }
    match r[1] {
        5 if r[4] == 0 && r[6] == 0 => Some(Answer::Silent),
        11 if r[8..10] == HEADSET[8..] && r[10] <= 100 => Some(Answer::Level { percent: r[10], charging: matches!(r[12], 1 | 2) }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_answer_is_not_taken_for_the_next_one() {
        let (first, second) = (ask(1, ROOT, 0, 0, &UNIFIED.to_be_bytes()), ask(1, ROOT, 0, 1, &STATUS.to_be_bytes()));
        assert_eq!(first[..6], [0x11, 1, 0, 8, 0x10, 4]);
        let late = [0x11, 1, 0, 8, 9, 0, 5];
        assert_eq!(answer(&first, &late), Some(Some(&[9, 0, 5][..])));
        assert_eq!(answer(&second, &late), None);
        // Nobody is there, in the short and in the long form.
        assert_eq!(answer(&first, &[0x10, 1, 0x8f, 0, 8, 8, 0]), Some(None));
        assert_eq!(answer(&first, &[0x11, 1, 0xff, 0, 8, 2, 0]), Some(None));
        assert_eq!(answer(&first, &[0x10, 2, 0x8f, 0, 8, 8, 0]), None);
        assert_eq!((answer(&first, &[0x10]), answer(&first, &[])), (None, None));
        assert_eq!(ask(6, 8, 1, 15, &[])[3], 0x1f);
    }
    #[test]
    fn levels() {
        let level = |percent, charging| Some(Answer::Level { percent, charging });
        assert_eq!(battery(UNIFIED, &[79, 8, 0, 0]), level(79, false));
        assert_eq!(battery(UNIFIED, &[0, 4, 1]), Some(Answer::Step { percent: 60, charging: true }));
        assert_eq!(battery(UNIFIED, &[0, 0, 0]), None);
        assert_eq!(battery(STATUS, &[41, 20, 0]), level(41, false));
        assert_eq!(battery(STATUS, &[0, 0, 3]), level(100, true));
        assert_eq!(battery(STATUS, &[0, 0, 1]), Some(Answer::Charging));
        assert_eq!((battery(STATUS, &[0, 0, 0]), battery(0x2121, &[50, 20, 0]), battery(UNIFIED, &[50])), (None, None, None));
        assert_eq!(BATTERIES.map(call), [1, 0]);
    }
    #[test]
    fn the_headset() {
        let says = |b: &[u8]| {
            let mut r = [0; 64];
            r[..b.len()].copy_from_slice(b);
            headset(&r)
        };
        assert_eq!(says(&[0x51, 11, 0, 3, 0x10, 0, 6, 0, 4, 10, 94, 0, 0]), Some(Answer::Level { percent: 94, charging: false }));
        assert_eq!(says(&[0x51, 11, 0, 3, 0x10, 0, 6, 0, 4, 10, 40, 0, 2]), Some(Answer::Level { percent: 40, charging: true }));
        assert_eq!(says(&[0x51, 5, 0, 3, 0, 0, 0]), Some(Answer::Silent), "switched off");
        assert_eq!(says(&[0x51, 5, 0, 3, 0, 0, 1]), None, "just switched on");
        assert_eq!(says(&[0x51, 3, 0, 3, 0x1a]), None, "handed on");
        assert_eq!(says(&[0x51, 11, 0, 3, 0x10, 0, 6, 0, 4, 1, 94]), None, "for another program");
        assert_eq!(headset(&[0x51]), None);
    }
}
