//! How the devices of `PRODUCTS` are asked, by maker, and the controllers that Windows has a driver for.
use super::*;
use smooth_core::devices::{atk, blackshark, evision, hyperx, keychron, pads, rapoo, razer, XINPUT};
use std::thread::sleep;
use windows::Win32::UI::Input::XboxController::*;

/// Controllers send their state all the time, so one report is enough. `pairing` is the number of the report with its address.
fn pad(h: &Hid, pairing: u8, answer: fn(&[u8]) -> Option<Answer>) -> Option<Said> {
    let r = h.next(Instant::now() + Duration::from_millis(200))?;
    // Over Bluetooth that report would switch the controller over to the long ones.
    let own = || if h.over_air { pads::serial(&h.serial()?) } else { pads::address(&h.feature(pairing)?) };
    let answer = answer(&r);
    Some(Said { answer, own: answer.filter(|a| *a != Answer::Silent).and_then(|_| own()), ..Default::default() })
}
pub fn dualsense(h: &Hid) -> Option<Said> {
    pad(h, 9, pads::dualsense)
}
pub fn dualshock4(h: &Hid) -> Option<Said> {
    pad(h, 0x12, pads::dualshock4)
}
pub fn dualshock4_adapter(h: &Hid) -> Option<Said> {
    // The adapter keeps its place, whichever controller it has.
    let answer = pads::dualshock4_adapter(&h.next(Instant::now() + Duration::from_millis(200))?);
    Some(Said { answer, ..Default::default() })
}

pub fn keychron_m5(h: &Hid) -> Option<Said> {
    h.ask_for(500, keychron::BATTERY, keychron::battery).map(Said::from)
}
pub fn keychron_receiver(h: &Hid) -> Option<Said> {
    match h.ask_for(500, keychron::PAIRED, keychron::paired)? {
        keychron::Mouse::Here => keychron_m5(h),
        keychron::Mouse::Asleep => Some(Answer::Silent.into()),
        keychron::Mouse::Another => Some(Said::default()),
    }
}

pub fn razer_mouse(h: &Hid) -> Option<Said> {
    let ask = |what| {
        h.set_feature(&razer::ask(what))?;
        (0..10).find_map(|_| {
            sleep(Duration::from_millis(30));
            Some(razer::answer(what, &h.feature(0)?)).filter(|r| *r != razer::Reply::Later)
        })
    };
    let razer::Reply::Says(level) = ask(razer::LEVEL)? else { return Some(Answer::Silent.into()) };
    Some(razer::battery(level, level > 0 && ask(razer::CHARGING) == Some(razer::Reply::Says(1))).into())
}

pub fn blackshark(h: &Hid) -> Option<Said> {
    h.set_feature(&blackshark::ask())?;
    for _ in 0..5 {
        sleep(Duration::from_millis(100));
        if let Some(a) = blackshark::answer(&h.feature(blackshark::NUMBER)?) {
            return Some(a.into());
        }
    }
    // The receiver is well, but the headphones are off.
    Some(Answer::Silent.into())
}

pub fn hyperx_alpha(h: &Hid) -> Option<Said> {
    let ask = |what| h.ask_for(500, &hyperx::ask(what), |r| hyperx::answer(what, r));
    if ask(hyperx::OFF)? == 1 {
        return Some(Answer::Silent.into());
    }
    let level = ask(hyperx::LEVEL)?;
    Some(hyperx::battery(level, ask(hyperx::CHARGING) == Some(1)).unwrap_or(Answer::Silent).into())
}

pub fn atk_yogo(h: &Hid) -> Option<Said> {
    h.tell(atk::BEGIN, Instant::now() + Duration::from_millis(400))?;
    sleep(Duration::from_millis(50));
    h.ask_for(1500, atk::BATTERY, atk::battery).map(Said::from)
}

/// Whoever moves the mouse now is heard. Nothing is asked, so a mouse at rest may be listened for again at once.
pub fn rapoo(h: &Hid) -> Option<Said> {
    let end = Instant::now() + Duration::from_secs(4);
    let heard = std::iter::from_fn(|| h.next(end)).find_map(|r| rapoo::battery(&r));
    Some(heard.unwrap_or(Answer::Silent).into())
}

pub fn evision(h: &Hid) -> Option<Said> {
    if !h.name().is_some_and(|n| n.trim().eq_ignore_ascii_case(evision::NAME)) {
        return Some(Said::default());
    }
    let answer = evision::ASK.iter().find_map(|(q, ms)| nobody_types().then(|| h.ask_for(*ms, q, |r| evision::battery(q, r)))?);
    answer.map(Said::from)
}

/// Whatever the Xbox driver knows. It has four places, and looking at empty ones costs Windows a search for controllers, so it is
/// only asked when one is there: their paths have a mark.
pub fn xbox(paths: &[String]) -> Vec<Socket> {
    if !paths.iter().any(|p| p.contains("&ig_")) {
        return vec![];
    }
    let level = |n| {
        let mut b = XINPUT_BATTERY_INFORMATION::default();
        let ok = unsafe { XInputGetBatteryInformation(n, BATTERY_DEVTYPE_GAMEPAD, &mut b) } == ERROR_SUCCESS.0;
        // Those on a cable have a type as well, but no battery.
        (ok && matches!(b.BatteryType, BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH)).then(|| pads::xbox(b.BatteryLevel.0))?
    };
    // The number of its place is all that tells one from another.
    let pads = (0..XUSER_MAX_COUNT).filter_map(|n| Some((n, level(n)?)));
    pads.map(|(n, answer)| Socket { model: XINPUT, name: "Xbox Controller".into(), kind: DeviceKind::Gamepad, place: n.to_string(), cable: false, answer }).collect()
}
