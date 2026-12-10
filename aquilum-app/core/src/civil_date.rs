//! Stateless civil calendar arithmetic shared by note search and conflict copies.
pub(crate) const NANOS_PER_SECOND: i64 = 1_000_000_000;
pub(crate) const SECONDS_PER_DAY: i64 = 86_400;

pub fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap(year) => 29,
        _ => 28,
    }
}

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn to_civil_at(nanos: i64, offset: i64) -> (i64, i64, i64, i64) {
    let seconds = nanos.div_euclid(NANOS_PER_SECOND) + offset;
    let day = seconds.div_euclid(SECONDS_PER_DAY);
    let inside = seconds.rem_euclid(SECONDS_PER_DAY);
    let (year, month, date) = civil_from_days(day);
    (year, month, date, inside)
}

fn civil_from_days(day: i64) -> (i64, i64, i64) {
    let shifted = day + 719_468;
    let era = if shifted >= 0 { shifted } else { shifted - 146_096 } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let date = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    (if month <= 2 { year + 1 } else { year }, month, date)
}

pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let year_of_era = shifted - era * 400;
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_offset_preserves_epoch_and_crosses_civil_day_boundaries() {
        assert_eq!(to_civil_at(0, 0), (1970, 1, 1, 0));
        assert_eq!(to_civil_at(-1, 0), (1969, 12, 31, 86399));
        assert_eq!(to_civil_at(0, -3600), (1969, 12, 31, 82800));
        assert_eq!(to_civil_at(0, 3600), (1970, 1, 1, 3600));
        let leap_day = days_from_civil(2024, 2, 29) * SECONDS_PER_DAY * NANOS_PER_SECOND;
        assert_eq!(to_civil_at(leap_day, 0), (2024, 2, 29, 0));
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
    }
}
