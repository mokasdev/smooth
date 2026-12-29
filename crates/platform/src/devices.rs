//! Batteries of wireless devices that Windows knows nothing about: their receivers answer when asked.
//!
//! Only products in `PRODUCTS` and `SLOW`, and the receivers of Logitech, are ever opened, and they are only asked for their state.
mod logitech;
mod makers;

use crate::drives::property;
use crate::util::{text, utf16};
use smooth_core::bluetooth::DeviceKind;
use smooth_core::devices::{compx, readings, ultimate2, Answer, Pace, Reading, Socket};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPKEY_Device_LocationPaths};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

struct Product {
    id: &'static str,
    name: &'static str,
    kind: DeviceKind,
    /// Vendor and product, as they stand in the path of the device.
    receivers: &'static [&'static str],
    cables: &'static [&'static str],
    /// The usage page and the usage of the part that answers. None of them: it is on a page of the maker, which nobody wrote down.
    talks: &'static [(u16, u16)],
    way: Way,
    /// Minutes between two questions, once it has told its level.
    every: i64,
    /// `None` if nothing comes back.
    ask: fn(&Hid) -> Option<Said>,
}

/// How a part is spoken to, and the least length of its reports.
#[derive(Clone, Copy)]
enum Way {
    /// It is written to and answers.
    Ask(u16),
    /// The same, but only while nobody types. Its number says little, so it is not listed before it has answered.
    AskAtRest(u16),
    /// It is never written to, for it tells by itself.
    Listen(u16),
    /// Question and answer lie in one place. Windows lets nobody read from a mouse, but this needs no right to.
    Feature(u16),
}

/// What came of asking once.
#[derive(Clone, Default)]
struct Said {
    /// `None` if there is nothing to list: it is something else, or does not tell.
    answer: Option<Answer>,
    /// Whether it is the device itself on its cable.
    wired: bool,
    /// A name of its own, the same on its cable and over the air.
    own: Option<String>,
}
impl From<Answer> for Said {
    fn from(a: Answer) -> Said {
        Said { answer: Some(a), ..Default::default() }
    }
}

const PRODUCTS: &[Product] = &[
    Product {
        id: "vxe-r1",
        name: "VXE Dragonfly R1",
        kind: DeviceKind::Mouse,
        receivers: &["vid_3554&pid_f58a"],
        cables: &["vid_3554&pid_f58c", "vid_373b&pid_1272"],
        talks: &[(0xff02, 2)],
        way: Way::Ask(17),
        every: 1,
        ask: compx_mouse,
    },
    Product {
        id: "8bitdo-ultimate2",
        name: "8BitDo Ultimate 2",
        kind: DeviceKind::Gamepad,
        receivers: &["vid_2dc8&pid_310b", "vid_2dc8&pid_6013"],
        cables: &["vid_2dc8&pid_6012"],
        talks: &[(0xff7a, 1), (0xffa0, 1)],
        way: Way::Ask(64),
        every: 1,
        ask: ultimate2_pad,
    },
    Product {
        id: "dualsense",
        name: "DualSense",
        kind: DeviceKind::Gamepad,
        receivers: &["vid&0002054c_pid&0ce6"],
        cables: &["vid_054c&pid_0ce6"],
        talks: &[(1, 5)],
        way: Way::Listen(64),
        every: 1,
        ask: makers::dualsense,
    },
    Product {
        id: "dualsense-edge",
        name: "DualSense Edge",
        kind: DeviceKind::Gamepad,
        receivers: &["vid&0002054c_pid&0df2"],
        cables: &["vid_054c&pid_0df2"],
        talks: &[(1, 5)],
        way: Way::Listen(64),
        every: 1,
        ask: makers::dualsense,
    },
    Product {
        id: "dualshock4",
        name: "DualShock 4",
        kind: DeviceKind::Gamepad,
        receivers: &["vid&0002054c_pid&05c4", "vid&0002054c_pid&09cc"],
        cables: &["vid_054c&pid_05c4", "vid_054c&pid_09cc"],
        talks: &[(1, 5)],
        way: Way::Listen(64),
        every: 1,
        ask: makers::dualshock4,
    },
    Product {
        id: "dualshock4",
        name: "DualShock 4",
        kind: DeviceKind::Gamepad,
        receivers: &["vid_054c&pid_0ba0"],
        cables: &[],
        talks: &[(1, 5)],
        way: Way::Listen(64),
        every: 1,
        ask: makers::dualshock4_adapter,
    },
    Product {
        id: "logitech-pro-x2",
        name: "Logitech G PRO X 2 LIGHTSPEED",
        kind: DeviceKind::Headphones,
        receivers: &["vid_046d&pid_0af7"],
        cables: &[],
        talks: &[(0xffa0, 1)],
        way: Way::Ask(64),
        every: 1,
        ask: logitech::headset,
    },
    Product {
        id: "keychron-m5",
        name: "Keychron M5",
        kind: DeviceKind::Mouse,
        receivers: &["vid_3434&pid_d028"],
        cables: &[],
        talks: &[(0xffc1, 1)],
        way: Way::Ask(64),
        every: 1,
        ask: makers::keychron_receiver,
    },
    Product {
        id: "keychron-m5",
        name: "Keychron M5",
        kind: DeviceKind::Mouse,
        receivers: &[],
        cables: &["vid_3434&pid_d048", "vid_3434&pid_d068"],
        talks: &[(0xffc1, 1)],
        way: Way::Ask(64),
        every: 1,
        ask: makers::keychron_m5,
    },
    Product {
        id: "razer-viper-v3-pro",
        name: "Razer Viper V3 Pro",
        kind: DeviceKind::Mouse,
        receivers: &["vid_1532&pid_00c1&mi_00"],
        cables: &["vid_1532&pid_00c0&mi_00"],
        talks: &[(1, 2)],
        way: Way::Feature(91),
        every: 1,
        ask: makers::razer_mouse,
    },
    Product {
        id: "razer-deathadder-v3-hyperspeed",
        name: "Razer DeathAdder V3 HyperSpeed",
        kind: DeviceKind::Mouse,
        receivers: &["vid_1532&pid_00c5&mi_00"],
        cables: &["vid_1532&pid_00c4&mi_00"],
        talks: &[(1, 2)],
        way: Way::Feature(91),
        every: 1,
        ask: makers::razer_mouse,
    },
    // It is made for any mouse, and only knows its own name.
    Product {
        id: "razer-hyperpolling",
        name: "Razer HyperPolling",
        kind: DeviceKind::Mouse,
        receivers: &["vid_1532&pid_00b3&mi_00"],
        cables: &[],
        talks: &[(1, 2)],
        way: Way::Feature(91),
        every: 1,
        ask: makers::razer_mouse,
    },
    Product {
        id: "razer-blackshark-v2-pro",
        name: "Razer BlackShark V2 Pro",
        kind: DeviceKind::Headphones,
        receivers: &["vid_1532&pid_0528&mi_03&col03"],
        cables: &[],
        talks: &[(0xff00, 1)],
        way: Way::Feature(64),
        every: 1,
        ask: makers::blackshark,
    },
    Product {
        id: "atk-yogo-75-pro",
        name: "ATK YOGO 75 Pro",
        kind: DeviceKind::Keyboard,
        receivers: &["vid_373b&pid_11ff"],
        cables: &[],
        talks: &[(0xff60, 0x61)],
        way: Way::Ask(11),
        every: 1,
        ask: makers::atk_yogo,
    },
    Product {
        id: "hyperx-cloud-alpha",
        name: "HyperX Cloud Alpha Wireless",
        kind: DeviceKind::Headphones,
        receivers: &["vid_03f0&pid_098d"],
        cables: &[],
        talks: &[],
        way: Way::Ask(4),
        every: 1,
        ask: makers::hyperx_alpha,
    },
];

/// These may take many seconds. All others are told before they are asked.
const SLOW: &[Product] = &[
    Product {
        id: "rapoo-mt760",
        name: "Rapoo MT760",
        kind: DeviceKind::Mouse,
        receivers: &["vid_24ae&pid_1870"],
        cables: &[],
        talks: &[(0xff00, 2)],
        way: Way::Listen(7),
        every: 5,
        ask: makers::rapoo,
    },
    Product {
        id: "evision-5088",
        name: smooth_core::devices::evision::NAME,
        kind: DeviceKind::Keyboard,
        receivers: &["vid_320f&pid_5088"],
        cables: &[],
        talks: &[(0xff1c, 0x92)],
        way: Way::AskAtRest(10),
        every: 10,
        ask: makers::evision,
    },
];

/// A part of one of them, for as long as it is plugged in.
#[derive(Default)]
struct Part {
    place: String,
    pace: Pace,
    /// `None` until it was found to be the part that answers.
    said: Option<Said>,
}
impl Part {
    fn answers(&self) -> bool {
        self.said.as_ref().is_some_and(|s| s.answer != Some(Answer::Silent))
    }
}
#[derive(Default)]
struct Known {
    parts: HashMap<String, Part>,
    logitech: logitech::Receivers,
}

/// Ask everything once that is due. What is known comes at once if somebody has to be waited for, and then again.
pub fn read(tell: impl Fn(Vec<Reading>)) {
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_default();
    let paths = interfaces();
    let now = unsafe { GetTickCount64() } as i64 / 1000;
    known.parts.retain(|p, _| paths.contains(p));
    let mut found = known.look(PRODUCTS, &paths, Some(now));
    found.extend(known.logitech.read(&paths, now));
    found.extend(makers::xbox(&paths));
    let all = |slow| readings([found.clone(), slow].concat());
    let first = all(known.look(SLOW, &paths, None));
    tell(first.clone());
    let then = all(known.look(SLOW, &paths, Some(now)));
    if then != first {
        tell(then);
    }
}
impl Known {
    /// Those of the products that are here. Without a time none is asked.
    fn look(&mut self, products: &[Product], paths: &[String], now: Option<i64>) -> Vec<Socket> {
        let mut found = vec![];
        for p in products {
            for (which, cable) in p.receivers.iter().map(|w| (w, false)).chain(p.cables.iter().map(|w| (w, true))) {
                let mut places: Vec<(String, Vec<&String>)> = vec![];
                for path in paths.iter().filter(|x| x.contains(which)) {
                    // Without a place it is one of a kind.
                    let part = self.parts.entry(path.clone()).or_insert_with(|| Part { place: place(path).unwrap_or_default(), ..Default::default() });
                    match places.iter_mut().find(|(at, _)| *at == part.place) {
                        Some((_, all)) => all.push(path),
                        None => places.push((part.place.clone(), vec![path])),
                    }
                }
                for (place, parts) in places {
                    if let Some(now) = now {
                        self.ask(p, &parts, now);
                    }
                    let said = parts.iter().filter_map(|x| self.parts[*x].said.as_ref()).max_by_key(|s| s.answer != Some(Answer::Silent));
                    let said = said.cloned().unwrap_or_else(|| unheard(p));
                    if let Some(answer) = said.answer {
                        found.push(Socket { model: p.id, name: p.name.into(), kind: p.kind, place: said.own.unwrap_or(place), cable: cable || said.wired, answer });
                    }
                }
            }
        }
        found
    }
    fn ask(&mut self, p: &Product, parts: &[&String], now: i64) {
        // Only one of its parts answers.
        let mut order = parts.to_vec();
        order.sort_by_key(|x| !self.parts[*x].answers());
        for path in order {
            let Some(part) = self.parts.get_mut(path) else { continue };
            if part.pace.due(now) && (!matches!(p.way, Way::AskAtRest(_)) || nobody_types()) {
                let Some(h) = Hid::open(path, p.talks, p.way) else {
                    // It was the one, and now another program keeps it to itself.
                    if let Some(a) = part.said.as_mut().and_then(|s| s.answer.as_mut()) {
                        *a = Answer::Silent;
                    }
                    continue;
                };
                match (p.ask)(&h) {
                    Some(said) => {
                        let level = !matches!(said.answer, None | Some(Answer::Silent));
                        part.pace.told(now, if level { p.every } else { 1 });
                        part.said = Some(said);
                    }
                    None => {
                        part.pace.silent(now);
                        let said = part.said.get_or_insert_with(|| unheard(p));
                        // What was not listed does not become so by its silence.
                        said.answer = said.answer.map(|_| Answer::Silent);
                    }
                }
            }
            if part.answers() {
                return;
            }
        }
    }
}

/// What to think of one that has not been heard yet.
fn unheard(p: &Product) -> Said {
    Said { answer: (!matches!(p.way, Way::AskAtRest(_))).then_some(Answer::Silent), ..Default::default() }
}
fn nobody_types() -> bool {
    crate::util::idle_seconds() >= 1
}

/// Where it is plugged in: the same for all parts of a device, and for whatever name it gives itself there.
fn place(path: &str) -> Option<String> {
    if over_air(path) {
        // Everything on Bluetooth hangs on the same radio.
        return Some(path.into());
    }
    unsafe {
        let id = property(|kind, b, n| CM_Get_Device_Interface_PropertyW(&HSTRING::from(path), &DEVPKEY_Device_InstanceId, kind, b, n, 0).into())?;
        let mut node = 0;
        (CM_Locate_DevNodeW(&mut node, &HSTRING::from(utf16(&id)), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS).then_some(())?;
        loop {
            // The parts of a device hang on it and have no place of their own.
            if let Some(all) = property(|kind, b, n| CM_Get_DevNode_PropertyW(node, &DEVPKEY_Device_LocationPaths, kind, b, n, 0).into()) {
                return utf16(&all).split("#USBMI(").next().map(str::to_string).filter(|p| !p.is_empty());
            }
            let child = node;
            (CM_Get_Parent(&mut node, child, 0) == CR_SUCCESS).then_some(())?;
        }
    }
}

/// Whether it is a path of classic Bluetooth, where the maker is written with four more numbers.
fn over_air(path: &str) -> bool {
    path.contains("vid&0002")
}

fn compx_mouse(h: &Hid) -> Option<Said> {
    // The receiver answers for a mouse that sleeps, with a level that means nothing.
    if h.ask(&compx::ask(compx::ONLINE), |r| compx::answers(compx::ONLINE, r)).is_some_and(|r| !compx::online(&r)) {
        return Some(Answer::Silent.into());
    }
    let r = h.ask(&compx::ask(compx::BATTERY), |r| compx::answers(compx::BATTERY, r))?;
    Some(compx::battery(&r).unwrap_or(Answer::Silent).into())
}

fn ultimate2_pad(h: &Hid) -> Option<Said> {
    let ask = |what: &[u8]| h.ask(what, |r| ultimate2::answers(what, r));
    let wired = ask(ultimate2::INFO).is_some_and(|r| ultimate2::wired(&r));
    if !wired && ask(ultimate2::LINK).is_some_and(|r| !ultimate2::linked(&r)) {
        return Some(Answer::Silent.into());
    }
    let level = ask(ultimate2::BATTERY).map(|r| ultimate2::battery(&r, wired).unwrap_or(Answer::Silent));
    // On its cable it is one by what it has said already.
    level.or(wired.then_some(Answer::Silent)).map(|a| Said { wired, ..a.into() })
}

/// The paths of all input devices, in lower case.
fn interfaces() -> Vec<String> {
    unsafe {
        let guid = HidD_GetHidGuid();
        // The list may grow between the two calls.
        for _ in 0..3 {
            let mut n = 0;
            if CM_Get_Device_Interface_List_SizeW(&mut n, &guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
                break;
            }
            let mut b = vec![0u16; n as usize];
            match CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut b, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) {
                CR_SUCCESS => return b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf16_lossy(s).to_lowercase()).collect(),
                CR_BUFFER_SMALL => continue,
                _ => break,
            }
        }
        vec![]
    }
}

/// One part of a device, open for questions.
struct Hid {
    file: Owned<HANDLE>,
    event: Owned<HANDLE>,
    read: usize,
    write: usize,
    feature: usize,
    over_air: bool,
}

impl Hid {
    /// `None` if it is not the part that answers, or another program keeps it to itself.
    fn open(path: &str, talks: &[(u16, u16)], way: Way) -> Option<Hid> {
        unsafe {
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
            let over_air = over_air(path);
            let path = HSTRING::from(path);
            // Without any access this disturbs nobody, and tells which part it is.
            let look = Owned::new(CreateFileW(&path, 0, share, None, OPEN_EXISTING, Default::default(), None).ok()?);
            let mut data = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(*look, &mut data) {
                return None;
            }
            let mut c = HIDP_CAPS::default();
            let ok = HidP_GetCaps(data, &mut c) == HIDP_STATUS_SUCCESS;
            let _ = HidD_FreePreparsedData(data);
            let (rights, long) = match way {
                Way::Ask(least) | Way::AskAtRest(least) => (GENERIC_READ.0 | GENERIC_WRITE.0, c.InputReportByteLength >= least && c.OutputReportByteLength >= least),
                Way::Listen(least) => (GENERIC_READ.0, c.InputReportByteLength >= least),
                Way::Feature(len) => (0, c.FeatureReportByteLength == len),
            };
            if !ok || !long || !(talks.contains(&(c.UsagePage, c.Usage)) || talks.is_empty() && c.UsagePage >= 0xff00) {
                return None;
            }
            Some(Hid {
                file: Owned::new(CreateFileW(&path, rights, share, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?),
                event: Owned::new(CreateEventW(None, true, false, None).ok()?),
                read: c.InputReportByteLength as usize,
                write: c.OutputReportByteLength as usize,
                feature: c.FeatureReportByteLength as usize,
                over_air,
            })
        }
    }

    /// Send a report and wait for the one that answers it; others may come in between.
    fn ask(&self, what: &[u8], answers: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        self.ask_for(400, what, |r| answers(r).then(|| r.to_vec()))
    }
    /// The same, for so many milliseconds, and with what `answer` makes of it.
    fn ask_for<T>(&self, ms: u64, what: &[u8], answer: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
        let end = Instant::now() + Duration::from_millis(ms);
        self.tell(what, end)?;
        while Instant::now() < end {
            if let Some(a) = answer(&self.next(end)?) {
                return Some(a);
            }
        }
        None
    }
    /// Only send a report. What came before it is of no interest.
    fn tell(&self, what: &[u8], end: Instant) -> Option<()> {
        let mut out = vec![0; self.write];
        out[..what.len()].copy_from_slice(what);
        unsafe {
            let _ = HidD_FlushQueue(*self.file);
        }
        self.finish(end, |o| unsafe { WriteFile(*self.file, Some(&out), None, Some(o)) }).map(drop)
    }
    /// The next report, if one comes before `end`.
    fn next(&self, end: Instant) -> Option<Vec<u8>> {
        let mut r = vec![0; self.read];
        let n = self.finish(end, |o| unsafe { ReadFile(*self.file, Some(&mut r), None, Some(o)) })?;
        r.truncate(n);
        Some(r)
    }
    fn set_feature(&self, what: &[u8]) -> Option<()> {
        unsafe { HidD_SetFeature(*self.file, what.as_ptr() as _, what.len() as u32) }.then_some(())
    }
    /// The feature report with that number.
    fn feature(&self, id: u8) -> Option<Vec<u8>> {
        let mut r = vec![0; self.feature];
        *r.first_mut()? = id;
        unsafe { HidD_GetFeature(*self.file, r.as_mut_ptr() as _, r.len() as u32) }.then_some(r)
    }
    fn name(&self) -> Option<String> {
        let mut b = [0u16; 126];
        unsafe { HidD_GetProductString(*self.file, b.as_mut_ptr() as _, size_of_val(&b) as u32) }.then(|| text(&b))
    }
    fn serial(&self) -> Option<String> {
        let mut b = [0u16; 126];
        unsafe { HidD_GetSerialNumberString(*self.file, b.as_mut_ptr() as _, size_of_val(&b) as u32) }.then(|| text(&b))
    }

    /// Run one transfer to its end, or call it off at `end`. Returns only when Windows is done with the buffers.
    fn finish(&self, end: Instant, start: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Option<usize> {
        unsafe {
            let mut o = OVERLAPPED { hEvent: *self.event, ..Default::default() };
            if let Err(e) = start(&mut o) {
                if e.code() != ERROR_IO_PENDING.to_hresult() {
                    return None;
                }
            }
            let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
            if WaitForSingleObject(*self.event, left) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(*self.file, Some(&o));
            }
            let mut n = 0;
            GetOverlappedResult(*self.file, &o, &mut n, true).ok()?;
            Some(n as usize)
        }
    }
}
