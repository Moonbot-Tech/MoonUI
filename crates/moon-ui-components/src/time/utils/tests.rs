use jiff::civil::{self, date};

use super::days_in_month;

#[test]
fn test_days() {
    #[track_caller]
    fn assert_case(date: civil::Date, expected: Vec<&str>) {
        let out = days_in_month(i32::from(date.year()), date.month() as u32)
            .iter()
            .map(|week| {
                week.iter()
                    .map(|d| {
                        if d.year() == date.year() && d.month() == date.month() {
                            format!("{:2}", d.day())
                        } else if d.year() == date.year() {
                            format!("{}-{}", d.month(), d.day())
                        } else {
                            format!("{}-{}-{}", d.year(), d.month(), d.day())
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect::<Vec<_>>();

        assert_eq!(out, expected);
    }

    assert_case(
        date(2024, 8, 1),
        vec![
            "7-28|7-29|7-30|7-31| 1| 2| 3",
            " 4| 5| 6| 7| 8| 9|10",
            "11|12|13|14|15|16|17",
            "18|19|20|21|22|23|24",
            "25|26|27|28|29|30|31",
        ],
    );
    assert_case(
        date(2025, 1, 1),
        vec![
            "2024-12-29|2024-12-30|2024-12-31| 1| 2| 3| 4",
            " 5| 6| 7| 8| 9|10|11",
            "12|13|14|15|16|17|18",
            "19|20|21|22|23|24|25",
            "26|27|28|29|30|31|2-1",
        ],
    );

    assert_case(
        date(2024, 2, 1),
        vec![
            "1-28|1-29|1-30|1-31| 1| 2| 3",
            " 4| 5| 6| 7| 8| 9|10",
            "11|12|13|14|15|16|17",
            "18|19|20|21|22|23|24",
            "25|26|27|28|29|3-1|3-2",
        ],
    );
    assert_case(
        date(2023, 2, 20),
        vec![
            "1-29|1-30|1-31| 1| 2| 3| 4",
            " 5| 6| 7| 8| 9|10|11",
            "12|13|14|15|16|17|18",
            "19|20|21|22|23|24|25",
            "26|27|28|3-1|3-2|3-3|3-4",
        ],
    );
}

/// Replacing the required sixth week with five rows hides August 30/31 from date selection.
#[test]
fn every_day_is_present_once_in_calendar_weeks() {
    for year in [2024_i16, 2026, 2100] {
        for month in 1..=12_i8 {
            let weeks = days_in_month(i32::from(year), month as u32);
            for day in 1..=date(year, month, 1).days_in_month() {
                let expected = date(year, month, day);
                assert_eq!(
                    weeks.iter().flatten().filter(|&&d| d == expected).count(),
                    1,
                    "{expected}"
                );
            }
            assert!(weeks.iter().all(|week| week.len() == 7));
        }
    }
}
