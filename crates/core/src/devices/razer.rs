//! Mice of Razer. The numbers are those of OpenRazer (<https://github.com/openrazer/openrazer>).
use super::Answer;

pub const LEVEL: u8 = 0x80;
pub const CHARGING: u8 = 0x84;
/// Which mark a mouse listens to depends on its age; all we know have this one.
const MARK: u8 = 0x1f;

/// The question as a feature report, with its number, 0, in front.
pub fn ask(what: u8) -> [u8; 91] {
    let mut q = [0; 91];
    (q[2], q[6], q[7], q[8]) = (MARK, 2, 7, what);
    q[89] = q[3..89].iter().fold(0, |a, b| a ^ b);
    q
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Says(u8),
    /// The receiver cannot reach the mouse.
    Asleep,
    /// Not done yet, or this is for another program: they all share one place for the answers.
    Later,
}
pub fn answer(what: u8, r: &[u8]) -> Reply {
    if r.len() < 91 || (r[2], r[7], r[8]) != (MARK, 7, what) {
        return Reply::Later;
    }
    match r[1] {
        2 => Reply::Says(r[10]),
        4 => Reply::Asleep,
        _ => Reply::Later,
    }
}
/// Of 255. A receiver that lost its mouse says 0; a mouse that is empty says nothing.
pub fn battery(level: u8, charging: bool) -> Answer {
    match level {
        0 => Answer::Silent,
        _ => Answer::Level { percent: ((level as u16 * 100 + 127) / 255) as u8, charging },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let q = ask(LEVEL);
        assert_eq!((q[2], &q[6..9], q[89]), (0x1f, &[2, 7, 0x80][..], 0x85));
        // As a mouse answered.
        let mut r = q;
        (r[1], r[10]) = (2, 0xee);
        assert_eq!(answer(LEVEL, &r), Reply::Says(0xee));
        assert_eq!(answer(CHARGING, &r), Reply::Later, "asked by another program");
        r[1] = 1;
        assert_eq!(answer(LEVEL, &r), Reply::Later);
        r[1] = 4;
        assert_eq!(answer(LEVEL, &r), Reply::Asleep);
        assert_eq!(answer(LEVEL, &r[..20]), Reply::Later);
    }
    #[test]
    fn levels() {
        assert_eq!([0xee, 255, 1].map(|n| battery(n, false)), [93, 100, 0].map(|percent| Answer::Level { percent, charging: false }));
        assert_eq!(battery(0, true), Answer::Silent);
    }
}
