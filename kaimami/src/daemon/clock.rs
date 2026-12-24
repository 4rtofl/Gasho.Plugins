// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The time a card was peeked at, by the person's clock. (The part `time` of a view has no seconds.)

const DAY: i64 = 24 * 60 * 60;

/// "12:04:31", with the date when it is not of today: "11/17 12:04:31", "2025/12/31 12:04:31". `at` and `now` are in
/// milliseconds since 1970, and the clock is `utc_offset` minutes ahead of UTC.
pub fn peeked_at(at: i64, now: i64, utc_offset: i32) -> String {
    let local = |ms: i64| ms.div_euclid(1000) + i64::from(utc_offset) * 60;
    let (at, today) = (local(at), local(now).div_euclid(DAY));
    let (day, s) = (at.div_euclid(DAY), at.rem_euclid(DAY));
    let time = format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    let (year, month, date) = civil(day);
    match () {
        () if day == today => time,
        () if year == civil(today).0 => format!("{month}/{date} {time}"),
        () => format!("{year}/{month}/{date} {time}"),
    }
}

/// The year, the month and the day of a day counted from 1970-01-01 (Howard Hinnant's civil_from_days).
fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let m = (5 * of_year + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    (year, month, of_year - (153 * m + 2) / 5 + 1)
}

#[cfg(test)]
mod tests {
    use super::civil;

    #[test]
    fn a_day_has_its_date() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(-1), (1969, 12, 31));
        assert_eq!(civil(11_016), (2000, 2, 29));
        assert_eq!(civil(11_017), (2000, 3, 1));
        assert_eq!(civil(20_818), (2026, 12, 31));
    }
}
