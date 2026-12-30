//! The time somewhere else: `time tokyo`, `도쿄 몇 시`, `9am est`, `tomorrow 18:00 berlin to seoul`. When the clocks change is a
//! matter of the rules Windows keeps for each zone and year, so those are handed in. Everything is in seconds since 1970,
//! in UTC or on a clock somewhere.
use crate::date::{Date, DAY};
use crate::i18n::language_code;
use crate::quickadd;
use crate::search::plain;

/// When a zone changes its clocks: the third Sunday of a month at two, or a certain day of one year.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    year: i32,
    month: u8,
    /// From Sunday on, as Windows counts.
    weekday: i64,
    /// The first to the fourth such day of the month, or 5 for its last. In a certain year it is the day itself.
    day: u8,
    /// Seconds after midnight, on the clock as it goes until then.
    time: i64,
}
impl Change {
    fn read(b: &[u8]) -> Option<Change> {
        let n = |i: usize| u16::from_le_bytes([b[i * 2], b[i * 2 + 1]]) as i64;
        // Some rules say 23:59:59.999 and mean midnight.
        let time = n(4) * 3600 + n(5) * 60 + n(6) + (n(7) >= 500) as i64;
        ((1..=12).contains(&n(1)) && (1..=31).contains(&n(3)) && n(2) < 7).then_some(Change { year: n(0) as i32, month: n(1) as u8, weekday: n(2), day: n(3) as u8, time })
    }
    fn at(&self, year: i32) -> i64 {
        let first = Date::new(year, self.month, 1);
        if self.year != 0 {
            return first.add(self.day as i64 - 1).at(0) + self.time;
        }
        let mut day = 1 + (self.weekday - (first.weekday() as i64 + 1)).rem_euclid(7) + (self.day as i64 - 1) * 7;
        while day > first.month_len() as i64 {
            day -= 7;
        }
        first.add(day - 1).at(0) + self.time
    }
}
/// What a zone does in one year. Both offsets are minutes ahead of UTC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    standard: i32,
    summer: i32,
    /// To summer time and back.
    changes: Option<(Change, Change)>,
}
impl Rule {
    /// The way Windows writes it into its registry: three numbers, the change back and the change to summer time.
    pub fn read(b: &[u8]) -> Option<Rule> {
        let b = b.get(..44)?;
        let n = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let (standard, summer) = (n(0).checked_add(n(4))?, n(0).checked_add(n(8))?);
        // Nowhere is it a day earlier or later.
        [standard, summer].iter().all(|o| o.unsigned_abs() < 1440).then(|| Rule { standard: -standard, summer: -summer, changes: Change::read(&b[28..]).zip(Change::read(&b[12..28])) })
    }
    /// For a computer that is told not to change its clock.
    pub fn without_summer(self) -> Rule {
        Rule { changes: None, ..self }
    }
    fn offset(&self, utc: i64, year: i32) -> i32 {
        let Some((to, back)) = self.changes else { return self.standard };
        let (to, back) = (to.at(year) - self.standard as i64 * 60, back.at(year) - self.summer as i64 * 60);
        // In the south the year begins in summer.
        let summer = if to < back { (to..back).contains(&utc) } else { !(back..to).contains(&utc) };
        if summer {
            self.summer
        } else {
            self.standard
        }
    }
}
/// The rule of a zone, by the name Windows has for it, or of this computer without one, in a year.
pub type Rules<'a> = &'a dyn Fn(Option<&str>, i32) -> Option<Rule>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Zone {
    /// The one of this computer.
    Own,
    Fixed(i32),
    /// The names Windows has for it. An older one does not know the first yet.
    Named(&'static str),
}
impl Zone {
    fn rule(self, year: i32, rules: Rules) -> Option<Rule> {
        match self {
            Zone::Own => rules(None, year),
            Zone::Fixed(offset) => Some(Rule { standard: offset, summer: offset, changes: None }),
            Zone::Named(names) => names.split('|').find_map(|n| rules(Some(n), year)),
        }
    }
    fn offset(self, utc: i64, rules: Rules) -> Option<i32> {
        let year = Date::of(utc).y;
        let rule = self.rule(year, rules)?;
        // Around New Year it can be another one there.
        let there = Date::of(utc + rule.standard as i64 * 60).y;
        let rule = if there == year { rule } else { self.rule(there, rules)? };
        Some(rule.offset(utc, there))
    }
}

/// A moment on the clock of a place.
#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    /// Its name, or nothing for this computer.
    pub place: String,
    pub secs: i64,
    /// Minutes ahead of UTC.
    pub offset: i32,
}
/// A time that was asked about and is not simply one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Odd {
    /// The clocks go back over it, so it comes a second time.
    Twice,
    /// The clocks go forward over it.
    Never,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub to: Clock,
    /// The time that was typed. None is asked for that of now.
    pub from: Option<Clock>,
    pub odd: Option<Odd>,
    /// Minutes between the place and this computer.
    pub ahead: i32,
}

/// All moments a clock shows this. It is asked a day before and after: no zone changes twice in that time.
fn moments(zone: Zone, secs: i64, rules: Rules) -> Option<(Vec<i64>, Option<Odd>)> {
    let around = [zone.offset(secs - 26 * 3600, rules)?, zone.offset(secs + 26 * 3600, rules)?];
    let with = |offset: i32| secs - offset as i64 * 60;
    let mut found: Vec<i64> = around.iter().map(|o| with(*o)).filter(|utc| zone.offset(*utc, rules).is_some_and(|o| with(o) == *utc)).collect();
    found.sort_unstable();
    found.dedup();
    Some(match found.len() {
        // As if the clocks had not changed yet, which is what a telephone does, too.
        0 => (vec![with(around[0])], Some(Odd::Never)),
        1 => (found, None),
        _ => (found, Some(Odd::Twice)),
    })
}

const TIME: [&str; 23] =
    ["time", "시간", "시각", "몇시", "время", "час", "czas", "godzina", "zeit", "uhrzeit", "heure", "hora", "ora", "saat", "ido", "gio", "tid", "tijd", "cas", "時間", "时间", "時刻", "時間は"];
/// What else such a question has in it.
const AROUND: [&str; 20] = ["what", "whats", "what's", "is", "it", "in", "at", "the", "now", "current", "지금", "현재", "몇", "시", "в", "во", "w", "сейчас", "um", "en"];
const TO: [&str; 9] = ["to", "in", "->", "→", "=>", "в", "na", "nach", "에서"];
const OWN: [&str; 5] = ["here", "local", "여기", "내", "tutaj"];

/// What `query` asks for, if it is the time somewhere. Two answers when the clocks go back over it.
pub fn answer(query: &str, utc: i64, rules: Rules) -> Vec<Answer> {
    find(query, utc, rules).unwrap_or_default()
}
fn find(query: &str, now: i64, rules: Rules) -> Option<Vec<Answer>> {
    let query = quickadd::narrow(query);
    let words: Vec<String> = query.split_whitespace().map(|w| plain(w.trim_matches(['?', ',', '？']))).filter(|w| !w.is_empty()).collect();
    if !(2..=10).contains(&words.len()) && !words.first().is_some_and(|w| TIME.iter().any(|t| !t.is_ascii() && w.len() > t.len() && w.ends_with(t))) {
        return None;
    }
    let own = Zone::Own.offset(now, rules)?;
    let clock = |(zone, place): &(Zone, String), utc: i64| {
        let offset = zone.offset(utc, rules)?;
        Some(Clock { place: place.clone(), secs: utc + offset as i64 * 60, offset })
    };
    let today = |zone: Zone| Some(Date::of(now + zone.offset(now, rules)? as i64 * 60));

    // Somebody who adds an appointment means no day that is over, but here it is one like any other.
    let given = words.iter().find_map(|w| Date::parse(w).filter(|_| w.len() == 10));
    let here = given.unwrap_or(Date::of(now + own as i64 * 60));
    let entry = quickadd::parse(&query, here, here);
    let Some(entry) = entry.filter(|e| e.minutes.is_some()) else {
        // Written together, as in 東京時間.
        let words: Vec<&str> = words.iter().flat_map(|w| TIME.iter().find_map(|t| w.strip_suffix(t).filter(|p| !t.is_ascii() && !p.is_empty()).map(|p| vec![p, t])).unwrap_or(vec![w])).collect();
        let place: Vec<&str> = words.iter().filter(|w| !TIME.contains(w) && !AROUND.contains(w)).copied().collect();
        let asked = words.iter().any(|w| TIME.contains(w)) || words.windows(2).any(|w| w == ["몇", "시"]);
        let to = clock(&zone(&place).filter(|_| asked)?, now)?;
        return Some(vec![Answer { ahead: to.offset - own, to, from: None, odd: None }]);
    };
    let title: Vec<String> = entry.title.split_whitespace().map(plain).filter(|w| !TIME.contains(&w.as_str())).collect();
    let title: Vec<&str> = title.iter().map(String::as_str).collect();
    let (from, to) = places(&title)?;
    // Tomorrow there may be another day than here.
    let there = given.or_else(|| today(from.0))?;
    let entry = quickadd::parse(&query, there, there)?;
    let (all, odd) = moments(from.0, entry.day.at(entry.minutes?), rules)?;
    let typed = |utc: i64| Clock { place: from.1.clone(), secs: entry.day.at(entry.minutes.unwrap_or(0)), offset: ((entry.day.at(entry.minutes.unwrap_or(0)) - utc) / 60) as i32 };
    all.into_iter()
        .map(|utc| {
            let to = clock(&to, utc)?;
            Some(Answer { ahead: to.offset - Zone::Own.offset(utc, rules)?, to, from: Some(typed(utc)), odd })
        })
        .collect()
}
/// Where the time is from and where it is wanted: `est`, `est to berlin`, `뉴욕 서울`.
fn places(title: &[&str]) -> Option<((Zone, String), (Zone, String))> {
    let own = || (Zone::Own, String::new());
    fn bare<'a>(mut words: &'a [&'a str]) -> &'a [&'a str] {
        while let [first, rest @ ..] = words {
            if !TO.contains(first) {
                break;
            }
            words = rest;
        }
        words
    }
    let title = bare(title);
    if let Some(from) = zone(title) {
        return Some((from, own()));
    }
    (1..title.len()).find_map(|i| {
        let (from, to) = (&title[..i], bare(&title[i..]));
        let from = from.strip_suffix(&["에서"]).unwrap_or(from);
        let to = if matches!(to, [w] if OWN.contains(w)) { own() } else { zone(to)? };
        let from = if matches!(from, [w] if OWN.contains(w)) { own() } else { zone(from)? };
        Some((from, to))
    })
}
fn zone(words: &[&str]) -> Option<(Zone, String)> {
    let name = words.join(" ");
    if let Some(offset) = offset(&words.concat()) {
        return Some((Zone::Fixed(offset), utc(offset)));
    }
    if let Some((short, offset)) = FIXED.iter().find(|f| f.0 == name) {
        return Some((Zone::Fixed(*offset), short.to_uppercase()));
    }
    let known = CITIES.iter().find(|c| plain(c.1) == name || c.2 == name || c.3.split('|').any(|n| n == name))?;
    Some((Zone::Named(known.0), if language_code() == "ko" { known.2 } else { known.1 }.into()))
}
/// `utc`, `utc+9`, `gmt-3:30`.
fn offset(word: &str) -> Option<i32> {
    let rest = word.strip_prefix("utc").or_else(|| word.strip_prefix("gmt"))?;
    if rest.is_empty() {
        return Some(0);
    }
    let (sign, rest) = rest.strip_prefix('+').map(|r| (1, r)).or_else(|| Some((-1, rest.strip_prefix(['-', '\u{2212}'])?)))?;
    let (h, m) = rest.split_once(':').unwrap_or((rest, "0"));
    let digits = |s: &str| (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    let (h, m): (i32, i32) = (h.parse().ok().filter(|_| digits(h))?, m.parse().ok().filter(|_| digits(m))?);
    let all = sign * (h * 60 + m);
    (m < 60 && (-12 * 60..=14 * 60).contains(&all)).then_some(all)
}
/// `UTC+9`, `UTC+5:30`.
pub fn utc(offset: i32) -> String {
    match offset {
        0 => "UTC".into(),
        o => format!("UTC{}", signed(o, |h, m| if m == 0 { h.to_string() } else { format!("{h}:{m:02}") })),
    }
}
/// How far a place is ahead: `+6h`, `-3h 30m`.
pub fn ahead(minutes: i32) -> String {
    signed(minutes, |h, m| match (h, m) {
        (h, 0) => crate::i18n::span(h as i64 * 3600).split(' ').next().unwrap_or_default().to_string(),
        (0, m) => crate::i18n::span(m as i64 * 60),
        (h, m) => crate::i18n::span((h * 60 + m) as i64 * 60),
    })
}
fn signed(minutes: i32, show: impl Fn(i32, i32) -> String) -> String {
    let m = minutes.abs();
    format!("{}{}", if minutes < 0 { "-" } else { "+" }, show(m / 60, m % 60))
}
/// Whether two moments on different clocks are on the same day.
pub fn same_day(a: i64, b: i64) -> bool {
    a.div_euclid(DAY) == b.div_euclid(DAY)
}

/// Short names that say themselves whether it is summer.
const FIXED: [(&str, i32); 32] = [
    ("est", -300),
    ("edt", -240),
    ("cst", -360),
    ("cdt", -300),
    ("mst", -420),
    ("mdt", -360),
    ("pst", -480),
    ("pdt", -420),
    ("akst", -540),
    ("akdt", -480),
    ("hst", -600),
    ("brt", -180),
    ("bst", 60),
    ("cet", 60),
    ("cest", 120),
    ("eet", 120),
    ("eest", 180),
    ("msk", 180),
    ("мск", 180),
    ("trt", 180),
    ("gst", 240),
    ("ist", 330),
    ("ict", 420),
    ("wib", 420),
    ("sgt", 480),
    ("hkt", 480),
    ("awst", 480),
    ("jst", 540),
    ("kst", 540),
    ("aest", 600),
    ("aedt", 660),
    ("nzst", 720),
];
/// The names of the zone in Windows, of the place in English and in Korean, and others it goes by, written plainly.
#[rustfmt::skip]
const CITIES: &[(&str, &str, &str, &str)] = &[
    ("Eastern Standard Time", "New York", "뉴욕", "nyc|et|eastern|нью-йорк|нью йорк|нью-йорке|nowy jork|nueva york|ニューヨーク|纽约|紐約"),
    ("Eastern Standard Time", "Washington", "워싱턴", "washington dc|вашингтон"),
    ("Eastern Standard Time", "Boston", "보스턴", "бостон|бостоне"),
    ("Eastern Standard Time", "Atlanta", "애틀랜타", "아틀란타|атланта"),
    ("Eastern Standard Time", "Miami", "마이애미", "майами"),
    ("Eastern Standard Time", "Detroit", "디트로이트", "детройт"),
    ("Eastern Standard Time", "Toronto", "토론토", "торонто|ottawa|오타와|montreal|몬트리올"),
    ("Central Standard Time", "Chicago", "시카고", "ct|central|чикаго"),
    ("Central Standard Time", "Dallas", "댈러스", "달라스|даллас"),
    ("Central Standard Time", "Houston", "휴스턴", "хьюстон"),
    ("Central Standard Time", "Austin", "오스틴", "остин"),
    ("Manitoba Standard Time|Central Standard Time", "Winnipeg", "위니펙", ""),
    ("Mountain Standard Time", "Denver", "덴버", "mt|mountain|денвер|денвере"),
    ("Alberta Standard Time|Mountain Standard Time", "Calgary", "캘거리", "edmonton|에드먼턴|калгари"),
    ("US Mountain Standard Time", "Phoenix", "피닉스", "финикс"),
    ("Pacific Standard Time", "Los Angeles", "로스앤젤레스", "la|pt|pacific|lax|엘에이|лос-анджелес|лос анджелес|лос-анджелесе|ロサンゼルス|洛杉矶|洛杉磯"),
    ("Pacific Standard Time", "San Francisco", "샌프란시스코", "sf|сан-франциско|сан франциско|旧金山|舊金山"),
    ("Pacific Standard Time", "Seattle", "시애틀", "сиэтл|сиэтле"),
    ("Pacific Standard Time", "Las Vegas", "라스베이거스", "라스베가스|лас-вегас"),
    ("British Columbia Standard Time|Pacific Standard Time", "Vancouver", "밴쿠버", "ванкувер|ванкувере"),
    ("Alaskan Standard Time", "Anchorage", "앵커리지", "alaska|알래스카|анкоридж"),
    ("Hawaiian Standard Time", "Honolulu", "호놀룰루", "hawaii|하와이|гонолулу"),
    ("Atlantic Standard Time", "Halifax", "핼리팩스", ""),
    ("Newfoundland Standard Time", "St. John's", "세인트존스", "st johns|newfoundland"),
    ("Central Standard Time (Mexico)", "Mexico City", "멕시코시티", "mexico|멕시코|мехико"),
    ("Cuba Standard Time", "Havana", "아바나", "la habana|гавана"),
    ("SA Pacific Standard Time", "Bogotá", "보고타", "богота"),
    ("SA Pacific Standard Time", "Lima", "리마", "лима"),
    ("Venezuela Standard Time", "Caracas", "카라카스", "каракас"),
    ("Pacific SA Standard Time", "Santiago", "산티아고", "chile|칠레|сантьяго"),
    ("E. South America Standard Time", "São Paulo", "상파울루", "rio de janeiro|rio|리우데자네이루|сан-паулу|сан паулу"),
    ("Argentina Standard Time", "Buenos Aires", "부에노스아이레스", "argentina|아르헨티나|буэнос-айрес|буэнос айрес"),
    ("Greenwich Standard Time", "Reykjavik", "레이캬비크", "iceland|아이슬란드|рейкьявик"),
    ("GMT Standard Time", "London", "런던", "uk|영국|лондон|лондоне|londyn|londres|londra|ロンドン|伦敦|倫敦"),
    ("GMT Standard Time", "Dublin", "더블린", "ireland|아일랜드|дублин|дублине"),
    ("GMT Standard Time", "Lisbon", "리스본", "lisboa|portugal|포르투갈|лиссабон|лиссабоне"),
    ("Romance Standard Time", "Paris", "파리", "france|프랑스|париж|париже|paryz|parigi|パリ|巴黎"),
    ("Romance Standard Time", "Madrid", "마드리드", "spain|스페인|мадрид|мадриде|barcelona|바르셀로나"),
    ("Romance Standard Time", "Brussels", "브뤼셀", "bruxelles|벨기에|брюссель|брюсселе"),
    ("Romance Standard Time", "Copenhagen", "코펜하겐", "kobenhavn|덴마크|копенгаген|копенгагене"),
    ("W. Europe Standard Time", "Berlin", "베를린", "germany|독일|берлин|берлине|ベルリン|柏林"),
    ("W. Europe Standard Time", "Munich", "뮌헨", "munchen|мюнхен"),
    ("W. Europe Standard Time", "Frankfurt", "프랑크푸르트", "франкфурт"),
    ("W. Europe Standard Time", "Rome", "로마", "roma|italy|이탈리아|рим|риме|rzym|milan|밀라노"),
    ("W. Europe Standard Time", "Amsterdam", "암스테르담", "네덜란드|амстердам|амстердаме"),
    ("W. Europe Standard Time", "Vienna", "빈", "wien|비엔나|오스트리아|вена|вене|wieden"),
    ("W. Europe Standard Time", "Zurich", "취리히", "geneva|제네바|스위스|цюрих|цюрихе"),
    ("W. Europe Standard Time", "Stockholm", "스톡홀름", "sweden|스웨덴|стокгольм|стокгольме"),
    ("W. Europe Standard Time", "Oslo", "오슬로", "norway|노르웨이|осло"),
    ("Central European Standard Time", "Warsaw", "바르샤바", "warszawa|poland|폴란드|варшава|варшаве"),
    ("Central European Standard Time", "Zagreb", "자그레브", "загреб|sarajevo"),
    ("Central Europe Standard Time", "Prague", "프라하", "praha|체코|прага|праге|praga"),
    ("Central Europe Standard Time", "Budapest", "부다페스트", "헝가리|будапешт|будапеште"),
    ("Central Europe Standard Time", "Belgrade", "베오그라드", "beograd|белград|београд|ljubljana|bratislava"),
    ("GTB Standard Time", "Athens", "아테네", "그리스|афины|афинах|αθηνα"),
    ("GTB Standard Time", "Bucharest", "부쿠레슈티", "bucuresti|루마니아|бухарест"),
    ("FLE Standard Time", "Helsinki", "헬싱키", "핀란드|хельсинки|tallinn|riga|vilnius"),
    ("FLE Standard Time", "Sofia", "소피아", "불가리아|софия"),
    ("FLE Standard Time", "Kyiv", "키이우", "kiev|키예프|우크라이나|киев|киеве|київ|києві|kijow"),
    ("Turkey Standard Time", "Istanbul", "이스탄불", "튀르키예|터키|ankara|стамбул|стамбуле"),
    ("Kaliningrad Standard Time", "Kaliningrad", "칼리닌그라드", "калининград|калининграде"),
    ("Russian Standard Time", "Moscow", "모스크바", "москва|москве|moskwa|moskau|莫斯科"),
    ("Russian Standard Time", "Saint Petersburg", "상트페테르부르크", "st petersburg|spb|санкт-петербург|питер|питере"),
    ("Belarus Standard Time", "Minsk", "민스크", "минск|минске"),
    ("Russia Time Zone 3|Russian Standard Time", "Samara", "사마라", "самара|самаре"),
    ("Ekaterinburg Standard Time", "Yekaterinburg", "예카테린부르크", "ekaterinburg|екатеринбург|екатеринбурге|екб"),
    ("N. Central Asia Standard Time", "Novosibirsk", "노보시비르스크", "новосибирск|новосибирске|нск"),
    ("Vladivostok Standard Time", "Vladivostok", "블라디보스토크", "владивосток|владивостоке"),
    ("Egypt Standard Time", "Cairo", "카이로", "egypt|이집트|каир|каире|القاهره"),
    ("Morocco Standard Time", "Casablanca", "카사블랑카", "모로코|касабланка"),
    ("W. Central Africa Standard Time", "Lagos", "라고스", "nigeria|나이지리아|лагос"),
    ("E. Africa Standard Time", "Nairobi", "나이로비", "kenya|케냐|найроби"),
    ("South Africa Standard Time", "Johannesburg", "요하네스버그", "cape town|케이프타운|йоханнесбург"),
    ("Israel Standard Time", "Jerusalem", "예루살렘", "tel aviv|텔아비브|israel|이스라엘|тель-авив|иерусалим"),
    ("Arab Standard Time", "Riyadh", "리야드", "doha|도하|kuwait|쿠웨이트|эр-рияд"),
    ("Arabic Standard Time", "Baghdad", "바그다드", "багдад"),
    ("Iran Standard Time", "Tehran", "테헤란", "이란|тегеран|تهران"),
    ("Arabian Standard Time", "Dubai", "두바이", "abu dhabi|아부다비|uae|дубай|дубае|dubaj|دبی"),
    ("Georgian Standard Time", "Tbilisi", "트빌리시", "тбилиси"),
    ("Caucasus Standard Time", "Yerevan", "예레반", "ереван|ереване"),
    ("Azerbaijan Standard Time", "Baku", "바쿠", "баку"),
    ("Afghanistan Standard Time", "Kabul", "카불", "кабул"),
    ("Pakistan Standard Time", "Karachi", "카라치", "islamabad|파키스탄|карачи"),
    ("West Asia Standard Time", "Tashkent", "타슈켄트", "우즈베키스탄|ташкент|ташкенте"),
    ("Qyzylorda Standard Time|West Asia Standard Time", "Almaty", "알마티", "алматы|алма-ата"),
    ("Qyzylorda Standard Time|West Asia Standard Time", "Astana", "아스타나", "카자흐스탄|астана|астане"),
    ("India Standard Time", "Delhi", "델리", "new delhi|뉴델리|india|인도|дели|दिल्ली|德里"),
    ("India Standard Time", "Mumbai", "뭄바이", "мумбаи|मुंबई|孟买"),
    ("India Standard Time", "Bengaluru", "벵갈루루", "bangalore|방갈로르|бангалор"),
    ("Sri Lanka Standard Time", "Colombo", "콜롬보", "스리랑카|коломбо"),
    ("Nepal Standard Time", "Kathmandu", "카트만두", "네팔|катманду"),
    ("Bangladesh Standard Time", "Dhaka", "다카", "방글라데시|дакка"),
    ("Myanmar Standard Time", "Yangon", "양곤", "미얀마|янгон"),
    ("SE Asia Standard Time", "Bangkok", "방콕", "thailand|태국|бангкок|бангкоке|กรุงเทพ|バンコク|曼谷"),
    ("SE Asia Standard Time", "Jakarta", "자카르타", "джакарта"),
    ("SE Asia Standard Time", "Hanoi", "하노이", "ha noi|vietnam|베트남|ханой|河内"),
    ("SE Asia Standard Time", "Ho Chi Minh City", "호찌민", "ho chi minh|saigon|sai gon|호치민|хошимин|胡志明市"),
    ("China Standard Time", "Beijing", "베이징", "china|중국|북경|пекин|пекине|pekin|peking|北京"),
    ("China Standard Time", "Shanghai", "상하이", "상해|шанхай|шанхае|szanghaj|上海"),
    ("China Standard Time", "Shenzhen", "선전", "심천|guangzhou|광저우|深圳|广州"),
    ("China Standard Time", "Hong Kong", "홍콩", "hk|гонконг|гонконге|香港"),
    ("Taipei Standard Time", "Taipei", "타이베이", "taiwan|대만|타이페이|тайбэй|台北|臺北"),
    ("Singapore Standard Time", "Singapore", "싱가포르", "싱가폴|сингапур|сингапуре|singapur|新加坡|シンガポール"),
    ("Singapore Standard Time", "Kuala Lumpur", "쿠알라룸푸르", "malaysia|말레이시아|куала-лумпур|吉隆坡"),
    ("Singapore Standard Time", "Manila", "마닐라", "philippines|필리핀|cebu|세부|манила"),
    ("Ulaanbaatar Standard Time", "Ulaanbaatar", "울란바토르", "ulan bator|몽골|улан-батор"),
    ("W. Australia Standard Time", "Perth", "퍼스", "перт"),
    ("Tokyo Standard Time", "Tokyo", "도쿄", "동경|japan|일본|osaka|오사카|токио|tokio|東京|东京"),
    ("Korea Standard Time", "Seoul", "서울", "korea|한국|busan|부산|сеул|сеуле|seul|ソウル|首尔|首爾"),
    ("North Korea Standard Time", "Pyongyang", "평양", "пхеньян"),
    ("Cen. Australia Standard Time", "Adelaide", "애들레이드", "аделаида"),
    ("E. Australia Standard Time", "Brisbane", "브리즈번", "брисбен"),
    ("AUS Eastern Standard Time", "Sydney", "시드니", "canberra|캔버라|сидней|сиднее|シドニー|悉尼|雪梨"),
    ("AUS Eastern Standard Time", "Melbourne", "멜버른", "мельбурн|мельбурне|墨尔本"),
    ("West Pacific Standard Time", "Guam", "괌", "гуам"),
    ("New Zealand Standard Time", "Auckland", "오클랜드", "wellington|웰링턴|new zealand|뉴질랜드|окленд|окленде"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set_language, tests::alone};

    /// Month, weekday, day, hour; the last one of the month is 5.
    type When = (u16, u16, u16, u16);
    fn written(offset: i32, back: Option<When>, to: Option<When>) -> Vec<u8> {
        let date = |w: Option<When>| {
            let (m, wd, d, h) = w.unwrap_or_default();
            // Midnight at the end of a day is written like this by Windows.
            let time = if h == 24 { [23, 59, 59, 999] } else { [h, 0, 0, 0] };
            [0, m, wd, d].into_iter().chain(time).flat_map(u16::to_le_bytes)
        };
        [-offset, 0, -60].into_iter().flat_map(i32::to_le_bytes).chain(date(back)).chain(date(to)).collect()
    }
    /// As Windows had them in 2026, on a computer in Korea. Egypt had no summer time before 2023.
    fn rules(name: Option<&str>, year: i32) -> Option<Rule> {
        let b = match name.unwrap_or("Korea Standard Time") {
            "Korea Standard Time" | "Tokyo Standard Time" => written(540, None, None),
            "W. Europe Standard Time" => written(60, Some((10, 0, 5, 3)), Some((3, 0, 5, 2))),
            "Eastern Standard Time" => written(-300, Some((11, 0, 1, 2)), Some((3, 0, 2, 2))),
            "Pacific Standard Time" => written(-480, Some((11, 0, 1, 2)), Some((3, 0, 2, 2))),
            "AUS Eastern Standard Time" => written(600, Some((4, 0, 1, 3)), Some((10, 0, 1, 2))),
            "Egypt Standard Time" if year < 2023 => written(120, None, None),
            "Egypt Standard Time" => written(120, Some((10, 4, 5, 24)), Some((4, 5, 5, 0))),
            "India Standard Time" => written(330, None, None),
            "E. South America Standard Time" => written(-180, None, None),
            _ => return None,
        };
        Rule::read(&b)
    }
    fn at(y: i32, m: u8, d: u8, h: i64, min: i64) -> i64 {
        Date::new(y, m, d).at(h * 60 + min)
    }
    fn offset_of(zone: &'static str, utc: i64) -> i32 {
        Zone::Named(zone).offset(utc, &rules).unwrap()
    }
    fn one(q: &str, now: i64) -> Answer {
        let all = answer(q, now, &rules);
        assert_eq!(all.len(), 1, "{q}: {all:?}");
        all.into_iter().next().unwrap()
    }

    #[test]
    fn the_clocks_change_when_windows_says_so() {
        let berlin = "W. Europe Standard Time";
        assert_eq!([at(2026, 3, 29, 0, 59), at(2026, 3, 29, 1, 0), at(2026, 10, 25, 0, 59), at(2026, 10, 25, 1, 0)].map(|t| offset_of(berlin, t)), [60, 120, 120, 60]);
        // The south has its summer around New Year, also where that has not come yet.
        let sydney = "AUS Eastern Standard Time";
        assert_eq!([at(2026, 1, 15, 0, 0), at(2026, 7, 15, 0, 0), at(2025, 12, 31, 20, 0), at(2026, 12, 31, 20, 0)].map(|t| offset_of(sydney, t)), [660, 600, 660, 660]);
        // It depends on the year, and midnight can be written as the last moment before it.
        let cairo = "Egypt Standard Time";
        assert_eq!([at(2022, 7, 1, 0, 0), at(2026, 7, 1, 0, 0), at(2026, 1, 1, 0, 0)].map(|t| offset_of(cairo, t)), [120, 180, 120]);
        assert_eq!([at(2026, 10, 29, 20, 59), at(2026, 10, 29, 21, 0)].map(|t| offset_of(cairo, t)), [180, 120]);
        assert_eq!(Rule::read(&[0; 43]), None);
        assert_eq!(rules(Some(berlin), 2026).unwrap().without_summer().offset(at(2026, 7, 1, 0, 0), 2026), 60);
        // An older Windows does not know the newer zones.
        assert_eq!(zone(&["vancouver"]).unwrap().0.offset(at(2026, 1, 1, 0, 0), &rules), Some(-480));
    }
    #[test]
    fn the_time_of_now() {
        let _g = alone();
        set_language("en");
        let now = at(2026, 7, 1, 15, 30);
        let a = one("time tokyo", now);
        assert_eq!((a.to.secs, a.to.place.as_str(), a.to.offset, a.ahead, a.from), (at(2026, 7, 2, 0, 30), "Tokyo", 540, 0, None));
        for q in ["time in Berlin", "berlin time", "what time is it in berlin?", "Zeit Berlin", "время берлин"] {
            let a = one(q, now);
            assert_eq!((a.to.secs, a.to.place.as_str(), a.ahead), (at(2026, 7, 1, 17, 30), "Berlin", -420), "{q}");
        }
        assert_eq!(one("time são paulo", now).to.place, "São Paulo");
        assert_eq!(one("東京時間", now).to.place, "Tokyo");
        assert_eq!((one("time utc+5:30", now).to.offset, one("time gmt-3", now).to.place), (330, "UTC-3".into()));
        set_language("ko");
        for q in ["도쿄 시간", "시간 도쿄", "도쿄시간", "도쿄 몇 시", "지금 도쿄 몇시?", "일본 현재 시간", "도쿄 시각"] {
            assert_eq!(one(q, now).to.place, "도쿄", "{q}");
        }
        set_language("en");
    }
    #[test]
    fn a_time_somewhere_becomes_ours() {
        let _g = alone();
        set_language("ko");
        // Eleven in the evening in Berlin.
        let now = at(2026, 7, 1, 21, 0);
        let from = |q: &str| {
            let a = one(q, now);
            (a.to.secs, a.to.place, a.from.unwrap().secs)
        };
        assert_eq!(from("9am est"), (at(2026, 7, 1, 23, 0), String::new(), at(2026, 7, 1, 9, 0)));
        assert_eq!(from("9am new york"), (at(2026, 7, 1, 22, 0), String::new(), at(2026, 7, 1, 9, 0)));
        for q in ["오후 3시 베를린", "베를린 오후 3시", "15:00 berlin", "3pm in berlin", "베를린 15시", "베를린 시간 오후 3시"] {
            assert_eq!(from(q), (at(2026, 7, 1, 22, 0), String::new(), at(2026, 7, 1, 15, 0)), "{q}");
        }
        for q in ["15:00 berlin to new york", "3pm berlin -> new york", "베를린 오후 3시 뉴욕", "베를린 에서 오후 3시 뉴욕", "15:00 berlin in new york"] {
            assert_eq!(from(q), (at(2026, 7, 1, 9, 0), "뉴욕".into(), at(2026, 7, 1, 15, 0)), "{q}");
        }
        assert_eq!(from("오후 3시 여기 베를린").0, at(2026, 7, 2, 8, 0), "here it is the second already");
        // By the rules of that day, not of today.
        assert_eq!(from("2026-12-24 9:00 berlin").0, at(2026, 12, 24, 17, 0));
        assert_eq!(from("2026-01-05 9:00 berlin").0, at(2026, 1, 5, 17, 0), "over, but a day like any other");
        assert_eq!(from("내일 오전 9시 베를린").0, at(2026, 7, 2, 16, 0));
        assert_eq!(from("2026-12-24 9:00 berlin to mumbai").0, at(2026, 12, 24, 13, 30));
        set_language("en");
    }
    #[test]
    fn a_time_that_comes_twice_or_never() {
        let _g = alone();
        set_language("en");
        let now = at(2026, 1, 10, 12, 0);
        let twice = answer("2026-10-25 2:30 berlin", now, &rules);
        assert_eq!(
            twice.iter().map(|a| (a.to.secs, a.from.as_ref().unwrap().offset, a.odd)).collect::<Vec<_>>(),
            [(at(2026, 10, 25, 9, 30), 120, Some(Odd::Twice)), (at(2026, 10, 25, 10, 30), 60, Some(Odd::Twice))]
        );
        let never = one("2026-03-29 2:30 berlin", now);
        assert_eq!((never.to.secs, never.odd), (at(2026, 3, 29, 10, 30), Some(Odd::Never)));
        for q in ["2026-10-25 1:59 berlin", "2026-10-25 3:00 berlin", "2026-03-29 1:59 berlin", "2026-03-29 3:00 berlin"] {
            assert_eq!(one(q, now).odd, None, "{q}");
        }
    }
    #[test]
    fn nothing_else_is_a_question_about_time() {
        let _g = alone();
        for language in ["en", "ko"] {
            set_language(language);
            for q in [
                "",
                "time",
                "tokyo",
                "utc",
                "시간",
                "도쿄",
                "time zone",
                "timer 10",
                "2+2",
                "18:00",
                "time nowhere",
                "18:00 nowhere",
                "time utc+20",
                "25:00 utc",
                "dentist 3pm berlin",
                "화면 시간",
                "3시",
            ] {
                assert_eq!(answer(q, 0, &rules), vec![], "{q}");
            }
        }
        set_language("en");
    }
    #[test]
    fn every_place_is_found_by_its_names() {
        let mut names = std::collections::HashSet::new();
        for (_, name, korean, also) in CITIES {
            for n in [plain(name), korean.to_string()].into_iter().chain(also.split('|').filter(|n| !n.is_empty()).map(String::from)) {
                assert_eq!(plain(&n), n, "is typed like this");
                assert!(names.insert(n.clone()) && !FIXED.iter().any(|f| f.0 == n), "{n} is there twice");
            }
        }
    }
    #[test]
    fn offsets_and_differences() {
        let _g = alone();
        set_language("en");
        assert_eq!([0, 540, -300, 330, -210].map(utc), ["UTC", "UTC+9", "UTC-5", "UTC+5:30", "UTC-3:30"]);
        assert_eq!([360, -480, 150, -30].map(ahead), ["+6h", "-8h", "+2h 30m", "-30m"]);
    }
}
