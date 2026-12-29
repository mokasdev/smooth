//! Mice, keyboards and headphones behind the receivers of Logitech. Each says itself what it is, so only the receivers are listed.
use super::*;
use smooth_core::devices::logitech::*;
use std::cell::Cell;
use std::collections::BTreeMap;

/// Those that speak HID++ 2.0 with what is behind them: Unifying, Bolt and Lightspeed.
const RECEIVERS: [&str; 11] = [
    "vid_046d&pid_c52b",
    "vid_046d&pid_c532",
    "vid_046d&pid_c548",
    "vid_046d&pid_c539",
    "vid_046d&pid_c53a",
    "vid_046d&pid_c53d",
    "vid_046d&pid_c53f",
    "vid_046d&pid_c541",
    "vid_046d&pid_c545",
    "vid_046d&pid_c547",
    "vid_046d&pid_c54d",
];
/// Minutes between two questions to a device that told its level. These do not know what they are asked for, so each is several.
const EVERY: i64 = 5;

pub fn headset(h: &Hid) -> Option<Said> {
    h.ask_for(1500, &HEADSET, smooth_core::devices::logitech::headset).map(Said::from)
}

/// By their place.
#[derive(Default)]
pub struct Receivers(HashMap<String, Receiver>);
#[derive(Default)]
struct Receiver {
    parts: Vec<String>,
    pace: Pace,
    /// Those that have answered since it was plugged in, by their place on it.
    devices: BTreeMap<u8, Device>,
}
struct Device {
    name: String,
    kind: DeviceKind,
    answer: Answer,
}

impl Receivers {
    pub fn read(&mut self, paths: &[String], now: i64) -> Vec<Socket> {
        self.0.values_mut().for_each(|r| r.parts.retain(|p| paths.contains(p)));
        for path in paths.iter().filter(|p| RECEIVERS.iter().any(|r| p.contains(r))) {
            if !self.0.values().any(|r| r.parts.contains(path)) {
                self.0.entry(place(path).unwrap_or_default()).or_default().parts.push(path.clone());
            }
        }
        self.0.retain(|_, r| !r.parts.is_empty());
        for r in self.0.values_mut().filter(|r| r.pace.due(now)) {
            r.ask(now);
        }
        let all = self.0.iter().flat_map(|(at, r)| r.devices.iter().map(move |(n, d)| (format!("{at}/{n}"), d)));
        all.map(|(place, d)| Socket { model: "logitech", name: d.name.clone(), kind: d.kind, place, cable: false, answer: d.answer }).collect()
    }
}
impl Receiver {
    fn ask(&mut self, now: i64) {
        let open = |usage, len| self.parts.iter().find_map(|p| Hid::open(p, &[(0xff00, usage)], Way::Ask(len)));
        let (Some(short), Some(long)) = (open(1, 7), open(2, 20)) else {
            self.devices.values_mut().for_each(|d| d.answer = Answer::Silent);
            return;
        };
        let line = Line { short, long, number: Cell::new(0) };
        let (mut told, mut silent) = (false, false);
        for n in PLACES {
            match line.device(n, self.devices.contains_key(&n)) {
                Reply::Says(d) => {
                    told = true;
                    self.devices.insert(n, d);
                }
                no => {
                    silent |= matches!(no, Reply::Nothing);
                    if let Some(d) = self.devices.get_mut(&n) {
                        d.answer = Answer::Silent;
                    }
                }
            }
        }
        match (told, silent) {
            (true, _) => self.pace.told(now, EVERY),
            // The receiver itself knows that nobody is awake, and asking it wakes nobody.
            (false, false) => self.pace.told(now, 1),
            (false, true) => self.pace.silent(now),
        }
    }
}

enum Reply<T> {
    Says(T),
    No,
    /// Nobody there, or fast asleep.
    Nothing,
}

/// A receiver that is open. It says in the short form that nobody is there, also when it was asked in the long one.
struct Line {
    short: Hid,
    long: Hid,
    number: Cell<u8>,
}
impl Line {
    fn device(&self, place: u8, known: bool) -> Reply<Device> {
        // One that is known may need more than a second to wake up. Where nobody was met yet nobody is waited for.
        let mut found = match self.call(place, ROOT, 0, &BATTERIES[0].to_be_bytes(), if known { 1800 } else { 400 }) {
            Reply::Says(a) => a.first().map(|i| (BATTERIES[0], *i)).filter(|(_, i)| *i != ROOT),
            Reply::No => None,
            Reply::Nothing => return Reply::Nothing,
        };
        // Where a feature is differs from device to device, and the place may have got another one. So it is always looked up.
        if found.is_none() {
            found = self.feature(place, BATTERIES[1]).map(|i| (BATTERIES[1], i));
        }
        let Some((feature, at)) = found else { return Reply::No };
        let Some(answer) = self.get(place, at, call(feature), &[]).and_then(|a| battery(feature, &a)) else { return Reply::No };
        let Some((name, kind)) = self.name(place) else { return Reply::No };
        Reply::Says(Device { name, kind, answer })
    }
    fn name(&self, place: u8) -> Option<(String, DeviceKind)> {
        let at = self.feature(place, NAME)?;
        let len = (*self.get(place, at, 0, &[])?.first()?).min(64) as usize;
        let mut name = vec![];
        while name.len() < len {
            let more = self.get(place, at, 1, &[name.len() as u8])?;
            if more.is_empty() {
                return None;
            }
            name.extend(more);
        }
        name.truncate(len);
        let name = String::from_utf8_lossy(&name).trim_matches(['\0', ' ']).to_string();
        let kind = self.get(place, at, 2, &[]).and_then(|a| Some(kind(*a.first()?))).unwrap_or_default();
        Some((if name.is_empty() { "Logitech".into() } else { name }, kind))
    }
    /// Where a feature is in a device, if it has it.
    fn feature(&self, place: u8, id: u16) -> Option<u8> {
        self.get(place, ROOT, 0, &id.to_be_bytes())?.first().copied().filter(|i| *i != ROOT)
    }
    fn get(&self, place: u8, feature: u8, function: u8, with: &[u8]) -> Option<Vec<u8>> {
        match self.call(place, feature, function, with, 400) {
            Reply::Says(a) => Some(a),
            _ => None,
        }
    }
    fn call(&self, place: u8, feature: u8, function: u8, with: &[u8], ms: u64) -> Reply<Vec<u8>> {
        self.number.set(self.number.get().wrapping_add(1));
        let q = ask(place, feature, function, self.number.get(), with);
        let end = Instant::now() + Duration::from_millis(ms);
        if self.long.tell(&q, end).is_none() {
            return Reply::Nothing;
        }
        while Instant::now() < end {
            for h in [&self.long, &self.short] {
                let r = h.next(end.min(Instant::now() + Duration::from_millis(20)));
                match r.as_deref().and_then(|r| answer(&q, r)) {
                    Some(Some(a)) => return Reply::Says(a.to_vec()),
                    Some(None) => return Reply::No,
                    // One that was pulled out fails at once.
                    None => std::thread::sleep(Duration::from_millis(1)),
                }
            }
        }
        Reply::Nothing
    }
}
