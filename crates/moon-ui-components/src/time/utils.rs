use jiff::{ToSpan as _, civil};

/// Return complete Sunday-first weeks for a month, retaining the five-row minimum.
///
/// Month zero and months past December are normalized across year boundaries.
/// Panics when the requested year or the surrounding grid exceeds jiff's date range
/// (years -9999..=9999).
pub(crate) fn days_in_month(year: i32, month: u32) -> Vec<Vec<civil::Date>> {
    let offset = i64::from(month) - 1;
    let year = year + offset.div_euclid(12) as i32;
    let month = offset.rem_euclid(12) as i8 + 1;
    let first = civil::Date::new(i16::try_from(year).unwrap(), month, 1).unwrap();
    let leading = i32::from(first.weekday().to_sunday_zero_offset());
    let weeks = ((leading + i32::from(first.days_in_month()) + 6) / 7).max(5);
    (0..weeks)
        .map(|week| {
            (0..7)
                .map(|day| first + (week * 7 + day - leading).days())
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests;
