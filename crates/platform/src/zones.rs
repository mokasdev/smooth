//! When the clocks change in a time zone, from what Windows keeps up to date about them.
use crate::util::{reg_bytes, reg_u32};
use smooth_core::world::Rule;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Time::{GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION, TIME_ZONE_ID_INVALID};

/// The rule of a zone in a year, by its name in the registry, or of this computer without one.
pub fn rule(zone: Option<&str>, year: i32) -> Option<Rule> {
    match zone {
        Some(zone) => named(zone, year),
        None => own(year),
    }
}
fn named(zone: &str, year: i32) -> Option<Rule> {
    let key = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{zone}");
    let years = format!(r"{key}\Dynamic DST");
    // Only zones whose rules have changed have some for single years. Those of the first and the last hold beyond them.
    let end = |name| reg_u32(HKEY_LOCAL_MACHINE, &years, name).map(|y| y as i32);
    let known = end("FirstEntry").zip(end("LastEntry")).filter(|(a, b)| a <= b).map(|(a, b)| year.clamp(a, b));
    let bytes = known.and_then(|y| reg_bytes(HKEY_LOCAL_MACHINE, &years, &y.to_string())).or_else(|| reg_bytes(HKEY_LOCAL_MACHINE, &key, "TZI"));
    Rule::read(&bytes?)
}
fn own(year: i32) -> Option<Rule> {
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    if unsafe { GetDynamicTimeZoneInformation(&mut z) } == TIME_ZONE_ID_INVALID {
        return None;
    }
    let name = String::from_utf16_lossy(z.TimeZoneKeyName.split(|c| *c == 0).next().unwrap_or_default());
    let written = || {
        let date = |d: windows::Win32::Foundation::SYSTEMTIME| [d.wYear, d.wMonth, d.wDayOfWeek, d.wDay, d.wHour, d.wMinute, d.wSecond, d.wMilliseconds].into_iter().flat_map(u16::to_le_bytes);
        let bytes: Vec<u8> = [z.Bias, z.StandardBias, z.DaylightBias].into_iter().flat_map(i32::to_le_bytes).chain(date(z.StandardDate)).chain(date(z.DaylightDate)).collect();
        Rule::read(&bytes)
    };
    let rule = Some(name).filter(|n| !n.is_empty()).and_then(|n| named(&n, year)).or_else(written)?;
    Some(if z.DynamicDaylightTimeDisabled { rule.without_summer() } else { rule })
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::date::Date;
    use smooth_core::world::answer;

    #[test]
    fn every_place_is_known_to_windows() {
        let noon = Date::new(2026, 7, 1).at(12 * 60);
        for (place, winter, summer) in [("cairo", 120, 180), ("tokyo", 540, 540), ("new york", -300, -240), ("sydney", 660, 600), ("vancouver", -480, -420), ("delhi", 330, 330)] {
            let offset = |day: &str| answer(&format!("{day} 12:00 {place}"), noon, &rule)[0].from.clone().unwrap().offset;
            assert_eq!((offset("2026-01-10"), offset("2026-07-10")), (winter, summer), "{place}");
        }
    }
    #[test]
    fn this_computer_agrees_with_the_clock_of_windows() {
        let now = crate::util::now();
        let own = &answer("time utc", now, &rule)[0];
        assert_eq!((own.to.secs, own.to.secs - own.ahead as i64 * 60), (now, crate::util::to_local(now)));
    }
}
