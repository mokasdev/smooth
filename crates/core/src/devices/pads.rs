//! Controllers of PlayStation, which tell their state all the time, and the steps the Xbox driver knows.
//! Where things stand in a report is known from `hid-playstation.c` of Linux.
use super::Answer;

/// USB reports have this length; the short ones over Bluetooth begin alike, but have no battery in them.
const USB: usize = 64;

fn state(r: &[u8], usb: usize, air: (u8, usize)) -> Option<u8> {
    match *r.first()? {
        1 if r.len() == USB => Some(r[usb]),
        id if id == air.0 => r.get(air.1).copied(),
        _ => None,
    }
}
fn tenths(n: u8) -> u8 {
    (n * 10 + 5).min(100)
}

/// A DualSense, with or without Edge. Over Bluetooth it says nothing about its battery until some program asks for long reports.
pub fn dualsense(r: &[u8]) -> Option<Answer> {
    let b = state(r, 53, (0x31, 54))?;
    match b >> 4 {
        how @ (0 | 1) => Some(Answer::Level { percent: tenths(b & 15), charging: how == 1 }),
        2 => Some(Answer::Level { percent: 100, charging: true }),
        // It is too hot, too cold or broken.
        _ => None,
    }
}
pub fn dualshock4(r: &[u8]) -> Option<Answer> {
    let b = state(r, 30, (0x11, 32))?;
    let percent = tenths(b & 15);
    (b & 15 <= 11).then_some(Answer::Level { percent, charging: b & 16 != 0 })
}
/// The same through the wireless adapter of Sony, which goes on when the controller is off.
pub fn dualshock4_adapter(r: &[u8]) -> Option<Answer> {
    if r.len() == USB && r[0] == 1 && r[31] & 4 != 0 {
        return Some(Answer::Silent);
    }
    dualshock4(r)
}

/// The Bluetooth address in the report about pairing. A controller that is here by cable and over the air has it in both places.
pub fn address(r: &[u8]) -> Option<String> {
    let six = r.get(1..7).filter(|b| b.iter().any(|b| *b != 0))?;
    Some(six.iter().rev().map(|b| format!("{b:02x}")).collect())
}
/// The same out of the serial number that Windows gives a controller over Bluetooth.
pub fn serial(s: &str) -> Option<String> {
    let hex: String = s.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase();
    (hex.len() == 12).then_some(hex)
}

/// From one of the four steps of XInput.
pub fn xbox(step: u8) -> Option<Answer> {
    let percent = *[5, 20, 60, 100].get(step as usize)?;
    Some(Answer::Step { percent, charging: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(len: usize, id: u8, at: usize, v: u8) -> Vec<u8> {
        let mut r = vec![0; len];
        (r[0], r[at]) = (id, v);
        r
    }
    fn level(percent: u8, charging: bool) -> Option<Answer> {
        Some(Answer::Level { percent, charging })
    }

    #[test]
    fn a_dualsense() {
        assert_eq!(dualsense(&report(64, 1, 53, 0x07)), level(75, false));
        assert_eq!(dualsense(&report(64, 1, 53, 0x1a)), level(100, true));
        assert_eq!(dualsense(&report(78, 0x31, 54, 0x20)), level(100, true));
        assert_eq!(dualsense(&report(78, 0x31, 54, 0xf3)), None, "a fault");
        // Windows fills the short one up to the longest there is.
        assert_eq!(dualsense(&report(78, 1, 9, 7)), None);
        assert_eq!(dualsense(&report(10, 1, 9, 7)), None);
        assert_eq!(dualsense(&[]), None);
    }
    #[test]
    fn a_dualshock() {
        assert_eq!(dualshock4(&report(64, 1, 30, 0x15)), level(55, true));
        assert_eq!(dualshock4(&report(64, 1, 30, 0x1b)), level(100, true));
        assert_eq!(dualshock4(&report(547, 0x11, 32, 0x0a)), level(100, false));
        assert_eq!(dualshock4(&report(547, 0x11, 32, 0x0f)), None);
        assert_eq!(dualshock4(&report(547, 1, 9, 5)), None);
        assert_eq!(dualshock4(&[0x11, 0]), None);
        let mut r = report(64, 1, 30, 0x05);
        assert_eq!(dualshock4_adapter(&r), level(55, false));
        r[31] = 4;
        assert_eq!(dualshock4_adapter(&r), Some(Answer::Silent));
    }
    #[test]
    fn cable_and_air_have_one_address() {
        let pairing = [9, 0x33, 0x22, 0x11, 0x51, 0xab, 0xa0, 8, 0x25];
        assert_eq!(address(&pairing), serial("A0:AB:51:11:22:33"));
        assert_eq!(address(&pairing).as_deref(), Some("a0ab51112233"));
        assert_eq!((address(&[0; 16]), address(&[9, 1]), serial("")), (None, None, None));
    }
    #[test]
    fn steps_of_an_xbox_controller() {
        assert_eq!([0, 1, 2, 3].map(|s| xbox(s).map(|a| matches!(a, Answer::Step { charging: false, .. }))), [Some(true); 4]);
        assert_eq!(xbox(2), Some(Answer::Step { percent: 60, charging: false }));
        assert_eq!(xbox(4), None);
    }
}
