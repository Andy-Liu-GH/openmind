//! 日历视图的日期算术：月历格子、闰年、月份平移。
//!
//! 只做纯计算，不碰 egui；面板按这里的输出画格子、点格子选中任务。
//! 日期用"1970-01-01 = 0"的整数天表示，与 `types::parse_iso_day` 同一口径。

/// 某年某月有多少天（1..=12）。
pub(crate) fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

pub(crate) fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// 该月 1 号是星期几：0 = 周日，6 = 周六（与常见日历排版一致）。
pub(crate) fn weekday_of_first(year: i32, month: u32) -> u32 {
    let day = crate::paths::days_from_civil(year, month, 1);
    // 1970-01-01 是周四（4）
    (day + 4).rem_euclid(7) as u32
}

/// 月份平移：`delta` 可为负，跨年自动进位。
pub(crate) fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let index = year as i64 * 12 + (month as i64 - 1) + delta as i64;
    let year = index.div_euclid(12) as i32;
    let month = (index.rem_euclid(12) + 1) as u32;
    (year, month)
}

/// 今天所在的年月。
pub(crate) fn month_of(day: i64) -> (i32, u32) {
    let (year, month, _) = crate::paths::civil_from_days(day);
    (year, month)
}

/// 一个月的格子：前置空格数 + 当月每天的天序号。日历按 7 列排，行数由调用方算。
pub(crate) fn month_cells(year: i32, month: u32) -> (u32, Vec<i64>) {
    let lead = weekday_of_first(year, month);
    let first = crate::paths::days_from_civil(year, month, 1);
    let days = days_in_month(year, month);
    (
        lead,
        (0..days as i64).map(|offset| first + offset).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_lengths_and_leap_years() {
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2026, 4), 30);
        assert_eq!(days_in_month(2026, 12), 31);
        assert!(is_leap(2024) && !is_leap(2026) && is_leap(2000) && !is_leap(1900));
    }

    #[test]
    fn shift_month_crosses_years_both_ways() {
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
        assert_eq!(shift_month(2026, 7, -19), (2024, 12));
        assert_eq!(shift_month(2026, 3, 24), (2028, 3));
        assert_eq!(shift_month(2026, 5, 0), (2026, 5));
    }

    #[test]
    fn first_weekday_matches_known_calendar() {
        // 2026-12-01 是周二；2026-06-01 是周一；2024-01-01 是周一
        assert_eq!(weekday_of_first(2026, 12), 2);
        assert_eq!(weekday_of_first(2026, 6), 1);
        assert_eq!(weekday_of_first(2024, 1), 1);
        // 1970-01-01 是周四
        assert_eq!(weekday_of_first(1970, 1), 4);
    }

    #[test]
    fn cells_cover_the_whole_month_contiguously() {
        let (lead, cells) = month_cells(2026, 12);
        assert_eq!(lead, 2);
        assert_eq!(cells.len(), 31);
        assert_eq!(crate::format_iso_day(cells[0]), "2026-12-01");
        assert_eq!(crate::format_iso_day(cells[30]), "2026-12-31");
        for window in cells.windows(2) {
            assert_eq!(window[1] - window[0], 1);
        }
        // 闰年二月
        let (_, cells) = month_cells(2024, 2);
        assert_eq!(cells.len(), 29);
    }

    #[test]
    fn month_of_round_trips_through_civil_conversion() {
        let day = crate::parse_iso_day("2026-12-02").expect("day");
        assert_eq!(month_of(day), (2026, 12));
        assert_eq!(month_of(day - 1), (2026, 12));
        assert_eq!(month_of(day - 2), (2026, 11));
    }
}
