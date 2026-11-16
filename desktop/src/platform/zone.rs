//! A named time zone ("America/New_York"), read from the bytes of its file
//! in the system's tz database: the offsets it has had, and the rule after
//! the last one. Plain logic over bytes, so the tests on every system cover
//! it; where the file comes from is each system's `time::zone`.

use super::LocalTime;

const DAY: i64 = 86_400;

#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    // Unix seconds, and the offset east of UTC in seconds from then on.
    changes: Vec<(i64, i64)>,
    // Before the first change.
    first: i64,
    // After the last change: the POSIX rule at the end of the file.
    rule: Option<Rule>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    standard: i64,
    summer: Option<Summer>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Summer {
    offset: i64,
    starts: Change,
    ends: Change,
}

// A day in the year and the local time on it, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    day: Day,
    at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Day {
    // Month 1 to 12, week 1 to 5 (5 is the last), weekday 0 (Sunday) to 6.
    Weekday(i64, i64, i64),
    // 1 to 365, February 29th never counted.
    Julian(i64),
    // 0 to 365, February 29th counted.
    Ordinal(i64),
}

// The names kennel looks up: "Area/City" or UTC, nothing that could climb
// out of the database's folder.
pub fn valid_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_+-/".contains(c);
    let starts = name.chars().next().is_some_and(|c| c.is_ascii_uppercase());
    let area = name.contains('/') || name == "UTC" || name == "GMT";
    starts
        && area
        && name.chars().all(plain)
        && name.split('/').all(|part| !part.is_empty() && part != "..")
}

impl Zone {
    // A TZif file (RFC 8536), version 1 or later.
    pub fn from_tzif(bytes: &[u8]) -> Option<Zone> {
        let head = Head::read(bytes)?;
        if head.version == 0 {
            return head.zone(&bytes[44..], 4, None);
        }
        // Version 2 and later repeat the data with 64-bit times, then end
        // with the rule.
        let next = bytes.get(44 + head.size(4)..)?;
        let head = Head::read(next)?;
        let data = next.get(44..)?;
        let footer = data.get(head.size(8)..)?;
        let footer = std::str::from_utf8(footer).ok()?.trim_matches('\n');
        let rule = (!footer.is_empty()).then(|| Rule::parse(footer)).flatten();
        head.zone(data, 8, rule)
    }

    // A zone that only has a rule, for the tests.
    #[cfg(test)]
    pub fn from_rule(rule: &str) -> Option<Zone> {
        let rule = Rule::parse(rule)?;
        Some(Zone {
            changes: Vec::new(),
            first: rule.standard,
            rule: Some(rule),
        })
    }

    // Seconds east of UTC at `unix`.
    pub fn offset(&self, unix: i64) -> i64 {
        let after = self.changes.partition_point(|&(at, _)| at <= unix);
        match (after, self.rule) {
            (0, Some(rule)) if self.changes.is_empty() => rule.offset(unix),
            (0, _) => self.first,
            (n, Some(rule)) if n == self.changes.len() => rule.offset(unix),
            (n, _) => self.changes[n - 1].1,
        }
    }

    pub fn local(&self, unix: i64) -> LocalTime {
        wall(unix + self.offset(unix))
    }

    // The unix time a wall clock reads here; a day past the month's end
    // rolls into the next, as mktime does. In the hour a clock skips or
    // repeats it is one of the two readings.
    pub fn to_unix(&self, year: i32, month: i32, day: i32, hour: i32, minute: i32) -> Option<i64> {
        if !(1..=12).contains(&month) {
            return None;
        }
        let days = civil_days(year as i64, month as i64, 1) + day as i64 - 1;
        let naive = days * DAY + hour as i64 * 3600 + minute as i64 * 60;
        let guess = naive - self.offset(naive);
        Some(naive - self.offset(guess))
    }
}

struct Head {
    version: u8,
    utc: usize,
    std: usize,
    leaps: usize,
    times: usize,
    types: usize,
    chars: usize,
}

impl Head {
    fn read(bytes: &[u8]) -> Option<Head> {
        if bytes.get(..4)? != b"TZif" {
            return None;
        }
        let count = |i: usize| {
            let b = bytes.get(20 + 4 * i..24 + 4 * i)?;
            Some(u32::from_be_bytes(b.try_into().ok()?) as usize)
        };
        Some(Head {
            version: match *bytes.get(4)? {
                0 => 0,
                v => v - b'0',
            },
            utc: count(0)?,
            std: count(1)?,
            leaps: count(2)?,
            times: count(3)?,
            types: count(4)?,
            chars: count(5)?,
        })
    }

    // The data block's length, with times of `width` bytes.
    fn size(&self, width: usize) -> usize {
        self.times * (width + 1)
            + self.types * 6
            + self.chars
            + self.leaps * (width + 4)
            + self.std
            + self.utc
    }

    fn zone(&self, data: &[u8], width: usize, rule: Option<Rule>) -> Option<Zone> {
        let data = data.get(..self.size(width))?;
        let (times, rest) = data.split_at(self.times * width);
        let (kinds, rest) = rest.split_at(self.times);
        let offsets: Vec<i64> = rest[..self.types * 6]
            .chunks(6)
            .map(|t| i32::from_be_bytes([t[0], t[1], t[2], t[3]]) as i64)
            .collect();
        let first = *offsets.first()?;
        let mut changes = Vec::with_capacity(self.times);
        for (at, &kind) in times.chunks(width).zip(kinds) {
            let at = match width {
                4 => i32::from_be_bytes(at.try_into().ok()?) as i64,
                _ => i64::from_be_bytes(at.try_into().ok()?),
            };
            changes.push((at, *offsets.get(kind as usize)?));
        }
        Some(Zone {
            changes,
            first,
            rule,
        })
    }
}

impl Rule {
    // "EST5EDT,M3.2.0,M11.1.0", "<+0530>-5:30", "CET-1CEST,M3.5.0,M10.5.0/3".
    pub fn parse(text: &str) -> Option<Rule> {
        let mut rest = text;
        name(&mut rest)?;
        // POSIX counts hours west; kennel counts seconds east.
        let standard = -clock(&mut rest)?;
        if rest.is_empty() {
            return Some(Rule {
                standard,
                summer: None,
            });
        }
        name(&mut rest)?;
        let offset = match rest.starts_with(',') {
            true => standard + 3600,
            false => -clock(&mut rest)?,
        };
        let change = |rest: &mut &str| {
            *rest = rest.strip_prefix(',')?;
            let day = day(rest)?;
            let at = match rest.strip_prefix('/') {
                Some(after) => {
                    *rest = after;
                    clock(rest)?
                }
                None => 7200,
            };
            Some(Change { day, at })
        };
        let starts = change(&mut rest)?;
        let ends = change(&mut rest)?;
        rest.is_empty().then_some(Rule {
            standard,
            summer: Some(Summer {
                offset,
                starts,
                ends,
            }),
        })
    }

    fn offset(&self, unix: i64) -> i64 {
        let Some(summer) = self.summer else {
            return self.standard;
        };
        let year = wall(unix + self.standard).year as i64;
        // Summer starts by the standard clock and ends by the summer one.
        let starts = summer.starts.unix(year) - self.standard;
        let ends = summer.ends.unix(year) - summer.offset;
        let inside = match starts < ends {
            true => starts <= unix && unix < ends,
            // South of the equator summer spans the new year.
            false => !(ends <= unix && unix < starts),
        };
        match inside {
            true => summer.offset,
            false => self.standard,
        }
    }
}

impl Change {
    // The wall clock reading in `year`, as seconds since 1970 on that clock.
    fn unix(&self, year: i64) -> i64 {
        let days = match self.day {
            Day::Weekday(month, week, weekday) => {
                let first = civil_days(year, month, 1);
                let wday = (first + 4).rem_euclid(7);
                let mut day = first + (weekday - wday).rem_euclid(7) + (week - 1) * 7;
                let next = civil_days(year + month / 12, month % 12 + 1, 1);
                while day >= next {
                    day -= 7;
                }
                day
            }
            Day::Julian(n) => {
                let leap = civil_days(year, 3, 1) - civil_days(year, 2, 28) == 2;
                civil_days(year, 1, 1) + n - 1 + i64::from(leap && n >= 60)
            }
            Day::Ordinal(n) => civil_days(year, 1, 1) + n,
        };
        days * DAY + self.at
    }
}

// A zone's abbreviation: letters, or anything in <...>.
fn name(rest: &mut &str) -> Option<()> {
    let len = match rest.strip_prefix('<') {
        Some(inside) => inside.find('>')? + 2,
        None => rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len()),
    };
    (len >= 3).then(|| *rest = &rest[len..])
}

// "[+-]hh[:mm[:ss]]", in seconds.
fn clock(rest: &mut &str) -> Option<i64> {
    let sign = match rest.chars().next()? {
        '-' => -1,
        _ => 1,
    };
    let text = rest.trim_start_matches(['+', '-']);
    let len = text
        .find(|c: char| !c.is_ascii_digit() && c != ':')
        .unwrap_or(text.len());
    let mut seconds = 0;
    for (i, part) in text[..len].split(':').enumerate() {
        let n: i64 = part.parse().ok()?;
        seconds += n * [3600, 60, 1].get(i)?;
    }
    *rest = &text[len..];
    Some(sign * seconds)
}

fn day(rest: &mut &str) -> Option<Day> {
    let len = rest.find([',', '/']).unwrap_or(rest.len());
    let (text, after) = rest.split_at(len);
    *rest = after;
    if let Some(m) = text.strip_prefix('M') {
        let mut parts = m.split('.').map(|p| p.parse::<i64>().ok());
        let (month, week, weekday) = (parts.next()??, parts.next()??, parts.next()??);
        let fits = (1..=12).contains(&month) && (1..=5).contains(&week) && weekday < 7;
        return (fits && weekday >= 0).then_some(Day::Weekday(month, week, weekday));
    }
    if let Some(n) = text.strip_prefix('J') {
        return n
            .parse()
            .ok()
            .filter(|n| (1..=365).contains(n))
            .map(Day::Julian);
    }
    text.parse()
        .ok()
        .filter(|n| (0..=365).contains(n))
        .map(Day::Ordinal)
}

// Days since 1970-01-01 of a date in the proleptic Gregorian calendar.
fn civil_days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month = (month + 9) % 12;
    let of_year = (153 * month + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

// What a clock at `seconds` since 1970 shows.
fn wall(seconds: i64) -> LocalTime {
    let days = seconds.div_euclid(DAY);
    let of_day = seconds.rem_euclid(DAY);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z - era * 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let m = (5 * of_year + 2) / 153;
    let day = of_year - (153 * m + 2) / 5 + 1;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    LocalTime {
        year: year as i32,
        month: month as i32,
        day: day as i32,
        hour: (of_day / 3600) as i32,
        minute: (of_day % 3600 / 60) as i32,
        weekday: (days + 4).rem_euclid(7) as i32,
        day_of_year: (days - civil_days(year, 1, 1)) as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(year: i32, month: i32, day: i32, hour: i32, minute: i32) -> i64 {
        Zone::from_rule("UTC0")
            .unwrap()
            .to_unix(year, month, day, hour, minute)
            .unwrap()
    }

    #[test]
    fn the_calendar_counts_days_like_the_unix_clock() {
        assert_eq!(utc(1970, 1, 1, 0, 0), 0);
        assert_eq!(utc(2000, 3, 1, 0, 0), 951_868_800);
        assert_eq!(utc(2026, 10, 18, 12, 30), 1_792_326_600);
        // A day past the month's end is the next month's.
        assert_eq!(utc(2026, 10, 32, 0, 0), utc(2026, 11, 1, 0, 0));
        let at = wall(1_792_326_600);
        assert_eq!(
            (at.year, at.month, at.day, at.hour, at.minute),
            (2026, 10, 18, 12, 30)
        );
        // Oct 18 2026 is a Sunday, the 291st day.
        assert_eq!((at.weekday, at.day_of_year), (0, 290));
        assert_eq!(wall(-1).year, 1969);
    }

    #[test]
    fn summer_time_starts_and_ends_by_the_rule() {
        let york = Zone::from_rule("EST5EDT,M3.2.0,M11.1.0").unwrap();
        // 2026: March 8th to November 1st, at 2am local.
        assert_eq!(york.offset(utc(2026, 1, 15, 12, 0)), -5 * 3600);
        assert_eq!(york.offset(utc(2026, 7, 15, 12, 0)), -4 * 3600);
        assert_eq!(york.offset(utc(2026, 3, 8, 6, 59)), -5 * 3600);
        assert_eq!(york.offset(utc(2026, 3, 8, 7, 0)), -4 * 3600);
        assert_eq!(york.offset(utc(2026, 11, 1, 5, 59)), -4 * 3600);
        assert_eq!(york.offset(utc(2026, 11, 1, 6, 0)), -5 * 3600);
        assert_eq!(
            york.to_unix(2026, 10, 18, 15, 40),
            Some(utc(2026, 10, 18, 19, 40))
        );
        let here = york.local(utc(2026, 10, 18, 19, 40));
        assert_eq!((here.day, here.hour, here.minute), (18, 15, 40));
        // South of the equator, and a zone with half hours and no summer.
        let sydney = Zone::from_rule("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap();
        assert_eq!(sydney.offset(utc(2026, 1, 15, 0, 0)), 11 * 3600);
        assert_eq!(sydney.offset(utc(2026, 7, 15, 0, 0)), 10 * 3600);
        let india = Zone::from_rule("IST-5:30").unwrap();
        assert_eq!(india.offset(0), 5 * 3600 + 1800);
        let quoted = Zone::from_rule("<+0530>-5:30").unwrap();
        assert_eq!(quoted.offset(0), 5 * 3600 + 1800);
        assert_eq!(Zone::from_rule("EST5EDT,M3.2.0"), None);
        assert_eq!(Zone::from_rule("5"), None);
    }

    // A version 2 file: an empty version 1 block, then the 64-bit one.
    fn tzif(changes: &[(i64, u8)], offsets: &[i32], footer: &str) -> Vec<u8> {
        let head = |times: u32, types: u32, chars: u32| {
            let mut h = b"TZif2".to_vec();
            h.extend([0; 15]);
            for n in [0, 0, 0, times, types, chars] {
                h.extend(u32::to_be_bytes(n));
            }
            h
        };
        let mut bytes = head(0, 1, 1);
        bytes.extend([0, 0, 0, 0, 0, 0, 0]);
        bytes.extend(head(changes.len() as u32, offsets.len() as u32, 1));
        for (at, _) in changes {
            bytes.extend(at.to_be_bytes());
        }
        bytes.extend(changes.iter().map(|c| c.1));
        for offset in offsets {
            bytes.extend(offset.to_be_bytes());
            bytes.extend([0, 0]);
        }
        bytes.push(0);
        bytes.extend(format!("\n{footer}\n").bytes());
        bytes
    }

    #[test]
    fn a_zone_file_gives_its_changes_then_its_rule() {
        let bytes = tzif(&[(1000, 1), (2000, 0)], &[3600, 7200], "XYZ-3");
        let zone = Zone::from_tzif(&bytes).unwrap();
        assert_eq!(zone.offset(0), 3600);
        assert_eq!(zone.offset(1000), 7200);
        assert_eq!(zone.offset(1999), 7200);
        assert_eq!(zone.offset(2000), 3 * 3600);
        assert_eq!(Zone::from_tzif(b"TZif2 cut short"), None);
        assert_eq!(
            Zone::from_tzif(b"not a zone file at all, just some text here"),
            None
        );
    }

    #[test]
    fn the_system_database_reads_when_it_is_there() {
        let Ok(bytes) = std::fs::read("/usr/share/zoneinfo/America/New_York") else {
            return;
        };
        let zone = Zone::from_tzif(&bytes).unwrap();
        assert_eq!(zone.offset(utc(2026, 1, 15, 12, 0)), -5 * 3600);
        assert_eq!(zone.offset(utc(2026, 7, 15, 12, 0)), -4 * 3600);
        // Past the file's last change, by its rule.
        assert_eq!(zone.offset(utc(2045, 7, 15, 12, 0)), -4 * 3600);
    }

    #[test]
    fn only_zone_names_are_looked_up() {
        assert!(valid_name("America/New_York"));
        assert!(valid_name("America/Argentina/Buenos_Aires"));
        assert!(valid_name("Etc/GMT+5"));
        assert!(valid_name("UTC"));
        assert!(!valid_name("esc to cancel"));
        assert!(!valid_name("Ctrl"));
        assert!(!valid_name("America/../../etc/passwd"));
        assert!(!valid_name("/etc/passwd"));
        assert!(!valid_name("America//York"));
        assert!(!valid_name("a/b"));
    }
}
