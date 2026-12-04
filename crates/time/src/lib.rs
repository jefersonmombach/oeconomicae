#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

//! Dates, cycles and fiscal years. Calendar arithmetic is delegated to `chrono`; this crate never
//! reads the system clock (the `clock` feature of `chrono` is off).

use std::fmt;

use chrono::{Datelike, Days, Months, NaiveDate, Timelike};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeError {
    InvalidMonth(u8),
    InvalidDay {
        year: i32,
        month: u8,
        day: u8,
    },
    /// Date arithmetic went past the range `chrono` can represent.
    OutOfRange,
    /// A cycle whose end is before its start.
    InvalidCycle {
        start: CivilDate,
        end: CivilDate,
    },
    EmptyFiscalYear,
    /// Days between two consecutive cycles belong to no cycle.
    CycleGap {
        after: CivilDate,
        next_start: CivilDate,
    },
    /// Two consecutive cycles share days (or are out of order).
    CyclesOverlap {
        previous_end: CivilDate,
        next_start: CivilDate,
    },
    /// Text that is not a `YYYY-MM-DD` date.
    InvalidDateText,
    /// Text that is not an RFC 3339 date and time.
    InvalidTimestampText,
}

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMonth(m) => write!(f, "mês inválido: {m}"),
            Self::InvalidDay { year, month, day } => {
                write!(f, "data inexistente: {day:02}/{month:02}/{year:04}")
            }
            Self::OutOfRange => write!(f, "data fora do intervalo aceito"),
            Self::InvalidCycle { start, end } => {
                write!(
                    f,
                    "o ciclo termina ({}) antes de começar ({})",
                    end.to_br_string(),
                    start.to_br_string()
                )
            }
            Self::EmptyFiscalYear => write!(f, "o exercício precisa de ao menos um ciclo"),
            Self::CycleGap { after, next_start } => write!(
                f,
                "os dias entre {} e {} ficam fora de qualquer ciclo",
                after.to_br_string(),
                next_start.to_br_string()
            ),
            Self::CyclesOverlap {
                previous_end,
                next_start,
            } => write!(
                f,
                "os ciclos se sobrepõem: um termina em {} e o seguinte começa em {}",
                previous_end.to_br_string(),
                next_start.to_br_string()
            ),
            Self::InvalidDateText => write!(f, "data inválida (use AAAA-MM-DD)"),
            Self::InvalidTimestampText => write!(f, "data e hora inválidas"),
        }
    }
}

impl std::error::Error for TimeError {}

/// A calendar month (`YYYY-MM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct YearMonth {
    year: i32,
    month: u8,
}

impl YearMonth {
    pub fn new(year: i32, month: u8) -> Result<Self, TimeError> {
        if !(1..=12).contains(&month) {
            return Err(TimeError::InvalidMonth(month));
        }
        Ok(Self { year, month })
    }

    pub const fn year(self) -> i32 {
        self.year
    }

    pub const fn month(self) -> u8 {
        self.month
    }
}

impl fmt::Display for YearMonth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

/// Timezone-free calendar date (`YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CivilDate(NaiveDate);

impl CivilDate {
    pub fn new(year: i32, month: u8, day: u8) -> Result<Self, TimeError> {
        if !(1..=12).contains(&month) {
            return Err(TimeError::InvalidMonth(month));
        }
        NaiveDate::from_ymd_opt(year, u32::from(month), u32::from(day))
            .map(Self)
            .ok_or(TimeError::InvalidDay { year, month, day })
    }

    pub fn year_month(self) -> YearMonth {
        YearMonth {
            year: self.year(),
            month: self.month(),
        }
    }

    pub fn year(self) -> i32 {
        self.0.year()
    }

    pub fn month(self) -> u8 {
        // chrono months are 1..=12, so the cast cannot truncate.
        self.0.month() as u8
    }

    pub fn day(self) -> u8 {
        // chrono days are 1..=31, so the cast cannot truncate.
        self.0.day() as u8
    }

    /// The date `days` days later.
    pub fn checked_add_days(self, days: u32) -> Result<Self, TimeError> {
        self.0
            .checked_add_days(Days::new(u64::from(days)))
            .map(Self)
            .ok_or(TimeError::OutOfRange)
    }

    /// The same day `months` months later; clamped to the month's last day (31-Jan + 1 = 28/29-Feb).
    pub fn checked_add_months(self, months: u32) -> Result<Self, TimeError> {
        self.0
            .checked_add_months(Months::new(months))
            .map(Self)
            .ok_or(TimeError::OutOfRange)
    }

    /// The same day `months` months earlier; clamped to the month's last day (31-Mar − 1 =
    /// 28/29-Feb).
    pub fn checked_sub_months(self, months: u32) -> Result<Self, TimeError> {
        self.0
            .checked_sub_months(Months::new(months))
            .map(Self)
            .ok_or(TimeError::OutOfRange)
    }

    /// The next day.
    pub fn succ(self) -> Result<Self, TimeError> {
        self.0.succ_opt().map(Self).ok_or(TimeError::OutOfRange)
    }

    /// The previous day.
    pub fn pred(self) -> Result<Self, TimeError> {
        self.0.pred_opt().map(Self).ok_or(TimeError::OutOfRange)
    }

    /// The date as Brazilians write it, `dd/mm/aaaa`. (`Display` gives `YYYY-MM-DD`, the form
    /// the database reads.)
    pub fn to_br_string(self) -> String {
        self.0.format("%d/%m/%Y").to_string()
    }

    /// Parses a `YYYY-MM-DD` date, the form PostgreSQL writes `date` in.
    pub fn parse_iso(text: &str) -> Result<Self, TimeError> {
        let bytes = text.as_bytes();
        let shape = bytes.len() == 10
            && bytes.iter().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    *b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            });
        let number = |range: std::ops::Range<usize>| {
            text.get(range)
                .and_then(|part| part.parse::<u16>().ok())
                .ok_or(TimeError::InvalidDateText)
        };
        if !shape {
            return Err(TimeError::InvalidDateText);
        }
        let year = i32::from(number(0..4)?);
        let month = u8::try_from(number(5..7)?).map_err(|_| TimeError::InvalidDateText)?;
        let day = u8::try_from(number(8..10)?).map_err(|_| TimeError::InvalidDateText)?;
        Self::new(year, month, day).map_err(|_| TimeError::InvalidDateText)
    }

    /// Signed number of days from `self` to `other` (positive when `other` is later).
    pub fn days_until(self, other: Self) -> i64 {
        other.0.signed_duration_since(self.0).num_days()
    }
}

impl From<NaiveDate> for CivilDate {
    fn from(value: NaiveDate) -> Self {
        Self(value)
    }
}

impl fmt::Display for CivilDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m-%d"))
    }
}

/// A period with free start and end dates, both inclusive (e.g. 24-Dez to 27-Jan).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cycle {
    start: CivilDate,
    end: CivilDate,
}

impl Cycle {
    pub fn new(start: CivilDate, end: CivilDate) -> Result<Self, TimeError> {
        if end < start {
            return Err(TimeError::InvalidCycle { start, end });
        }
        Ok(Self { start, end })
    }

    pub const fn start(self) -> CivilDate {
        self.start
    }

    pub const fn end(self) -> CivilDate {
        self.end
    }

    pub fn contains(self, date: CivilDate) -> bool {
        self.start <= date && date <= self.end
    }

    /// Number of days in the cycle, counting both ends.
    pub fn days(self) -> i64 {
        self.start.days_until(self.end).saturating_add(1)
    }

    /// The cycle as the spreadsheet names it, `24/Dez a 23/Jan` (`docs/sheets/gemini.md` §3.1).
    pub fn to_br_string(self) -> String {
        let short = |date: CivilDate| {
            let month = MONTHS_BR
                .get(usize::from(date.month()).saturating_sub(1))
                .copied()
                .unwrap_or("?");
            format!("{:02}/{month}", date.day())
        };
        format!("{} a {}", short(self.start), short(self.end))
    }
}

/// Month abbreviations in Brazilian Portuguese, January first.
const MONTHS_BR: [&str; 12] = [
    "Jan", "Fev", "Mar", "Abr", "Mai", "Jun", "Jul", "Ago", "Set", "Out", "Nov", "Dez",
];

impl fmt::Display for Cycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}", self.start, self.end)
    }
}

/// A fiscal year: an ordered set of contiguous, non-overlapping cycles. Its label is the year it
/// is named after (the 2027 fiscal year may start on 24-Dez-2026).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiscalYear {
    label: i32,
    cycles: Vec<Cycle>,
}

impl FiscalYear {
    /// How far before the first cycle the lead-in reaches, in months.
    pub const LEAD_IN_MONTHS: u32 = 2;

    /// Accepts cycles in date order where each starts the day after the previous one ends.
    pub fn new(label: i32, cycles: Vec<Cycle>) -> Result<Self, TimeError> {
        if cycles.is_empty() {
            return Err(TimeError::EmptyFiscalYear);
        }
        for pair in cycles.windows(2) {
            let [previous, next] = pair else {
                continue;
            };
            let expected = previous.end.succ()?;
            if next.start > expected {
                return Err(TimeError::CycleGap {
                    after: previous.end,
                    next_start: next.start,
                });
            }
            if next.start < expected {
                return Err(TimeError::CyclesOverlap {
                    previous_end: previous.end,
                    next_start: next.start,
                });
            }
        }
        Ok(Self { label, cycles })
    }

    pub const fn label(&self) -> i32 {
        self.label
    }

    pub fn cycles(&self) -> &[Cycle] {
        &self.cycles
    }

    /// First day of the first cycle.
    pub fn start(&self) -> Option<CivilDate> {
        self.cycles.first().map(|c| c.start)
    }

    /// Last day of the last cycle.
    pub fn end(&self) -> Option<CivilDate> {
        self.cycles.last().map(|c| c.end)
    }

    pub fn contains(&self, date: CivilDate) -> bool {
        self.cycle_index_of(date).is_some()
    }

    /// First day of the lead-in: the [`Self::LEAD_IN_MONTHS`] months before the first cycle.
    /// A card purchase made then is paid, and so recorded, in this year: every monthly
    /// statement due in the year collects purchases from at most that far back.
    pub fn lead_in_start(&self) -> Option<CivilDate> {
        self.start()?.checked_sub_months(Self::LEAD_IN_MONTHS).ok()
    }

    /// True when `date` falls in the lead-in, before the first cycle.
    pub fn in_lead_in(&self, date: CivilDate) -> bool {
        match (self.lead_in_start(), self.start()) {
            (Some(from), Some(start)) => from <= date && date < start,
            _ => false,
        }
    }

    /// Index of the cycle that holds `date`, if the date is inside the fiscal year.
    pub fn cycle_index_of(&self, date: CivilDate) -> Option<usize> {
        self.cycles
            .binary_search_by(|cycle| {
                if date < cycle.start {
                    std::cmp::Ordering::Greater
                } else if date > cycle.end {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .ok()
    }

    /// The cycle that holds `date`.
    pub fn cycle_of(&self, date: CivilDate) -> Option<Cycle> {
        self.cycle_index_of(date)
            .and_then(|i| self.cycles.get(i))
            .copied()
    }
}

/// An instant, in whole seconds since 1970-01-01 UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    pub const fn from_unix_seconds(seconds: i64) -> Self {
        Self(seconds)
    }

    pub const fn unix_seconds(self) -> i64 {
        self.0
    }

    /// Parses RFC 3339 text (`2026-12-04T13:05:09.123456+00:00`), the form PostgREST writes
    /// `timestamptz` in. Fractions of a second are dropped.
    pub fn parse_rfc3339(text: &str) -> Result<Self, TimeError> {
        chrono::DateTime::parse_from_rfc3339(text)
            .map(|at| Self(at.timestamp()))
            .map_err(|_| TimeError::InvalidTimestampText)
    }

    /// The date and time on a clock `offset_seconds` east of UTC.
    pub fn local(self, offset_seconds: i32) -> Result<LocalDateTime, TimeError> {
        let at = chrono::DateTime::from_timestamp(self.0, 0)
            .ok_or(TimeError::OutOfRange)?
            .naive_utc()
            .checked_add_signed(chrono::TimeDelta::seconds(i64::from(offset_seconds)))
            .ok_or(TimeError::OutOfRange)?;
        let part = |value: u32| u8::try_from(value).map_err(|_| TimeError::OutOfRange);
        Ok(LocalDateTime {
            date: CivilDate(at.date()),
            hour: part(at.hour())?,
            minute: part(at.minute())?,
        })
    }
}

/// A date and time on a wall clock, to the minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalDateTime {
    pub date: CivilDate,
    pub hour: u8,
    pub minute: u8,
}

impl LocalDateTime {
    /// As Brazilians write it, `dd/mm/aaaa hh:mm`.
    pub fn to_br_string(self) -> String {
        format!(
            "{} {:02}:{:02}",
            self.date.to_br_string(),
            self.hour,
            self.minute
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cycle_reads_as_day_and_month_name() {
        let date = |y, m, d| CivilDate::new(y, m, d).unwrap();
        let cycle = Cycle::new(date(2026, 12, 24), date(2027, 1, 23)).unwrap();
        assert_eq!(cycle.to_br_string(), "24/Dez a 23/Jan");
        let cycle = Cycle::new(date(2027, 2, 1), date(2027, 2, 9)).unwrap();
        assert_eq!(cycle.to_br_string(), "01/Fev a 09/Fev");
    }

    #[test]
    fn a_database_timestamp_reads_as_local_wall_clock_time() {
        let at = Timestamp::parse_rfc3339("2026-12-04T01:30:59.987654+00:00").unwrap();
        assert_eq!(at.unix_seconds(), 1_796_347_859);
        let brasilia = at.local(-3 * 3600).unwrap();
        assert_eq!(brasilia.to_br_string(), "03/12/2026 22:30");
        assert_eq!(at.local(0).unwrap().to_br_string(), "04/12/2026 01:30");
        assert_eq!(
            Timestamp::parse_rfc3339("2026-12-04"),
            Err(TimeError::InvalidTimestampText)
        );
        assert_eq!(
            Timestamp::from_unix_seconds(i64::MAX).local(0),
            Err(TimeError::OutOfRange)
        );
    }

    #[test]
    fn the_lead_in_is_the_two_months_before_the_first_cycle() {
        let year = FiscalYear::new(
            2027,
            vec![
                c(d(2026, 12, 24), d(2027, 1, 27)),
                c(d(2027, 1, 28), d(2027, 2, 24)),
            ],
        )
        .unwrap();
        assert_eq!(year.lead_in_start(), Some(d(2026, 10, 24)));
        assert!(year.in_lead_in(d(2026, 10, 24)));
        assert!(year.in_lead_in(d(2026, 12, 23)));
        assert!(!year.in_lead_in(d(2026, 10, 23)));
        assert!(!year.in_lead_in(d(2026, 12, 24)), "the year itself");
        assert!(!year.in_lead_in(d(2027, 2, 25)), "after the year");

        // Clamped to the month's last day, as PostgreSQL's `date - interval '2 months'` is.
        let april = FiscalYear::new(2027, vec![c(d(2027, 4, 30), d(2027, 5, 29))]).unwrap();
        assert_eq!(april.lead_in_start(), Some(d(2027, 2, 28)));
    }

    fn d(y: i32, m: u8, day: u8) -> CivilDate {
        CivilDate::new(y, m, day).unwrap()
    }

    fn c(start: CivilDate, end: CivilDate) -> Cycle {
        Cycle::new(start, end).unwrap()
    }

    #[test]
    fn parses_only_iso_dates() {
        assert_eq!(
            CivilDate::parse_iso("2026-12-24"),
            Ok(CivilDate::new(2026, 12, 24).unwrap())
        );
        assert_eq!(CivilDate::parse_iso("2024-02-29").unwrap().day(), 29);
        for text in [
            "",
            "2026-2-4",
            "2026-02-30",
            "2026-13-01",
            "26-12-24",
            "2026/12/24",
            "2026-12-24T00",
            " 2026-12-2",
            "+2026-12-2",
            "２０２６-12-24",
        ] {
            assert_eq!(
                CivilDate::parse_iso(text),
                Err(TimeError::InvalidDateText),
                "{text:?}"
            );
        }
    }

    #[test]
    fn validates_dates_through_chrono() {
        let leap = d(2024, 2, 29);
        assert_eq!(leap.year_month(), YearMonth::new(2024, 2).unwrap());
        assert_eq!(
            CivilDate::new(2026, 2, 29),
            Err(TimeError::InvalidDay {
                year: 2026,
                month: 2,
                day: 29
            })
        );
        assert_eq!(
            CivilDate::new(2026, 13, 1),
            Err(TimeError::InvalidMonth(13))
        );
        assert_eq!(CivilDate::new(2026, 0, 1), Err(TimeError::InvalidMonth(0)));
        assert_eq!(YearMonth::new(2026, 13), Err(TimeError::InvalidMonth(13)));
        assert_eq!(d(2026, 12, 31).succ(), Ok(d(2027, 1, 1)));
        assert_eq!(d(2024, 2, 28).checked_add_days(1), Ok(d(2024, 2, 29)));
        assert_eq!(d(2027, 1, 1).pred(), Ok(d(2026, 12, 31)));
        assert_eq!(d(2026, 12, 24).checked_add_months(2), Ok(d(2027, 2, 24)));
        assert_eq!(d(2027, 1, 31).checked_add_months(1), Ok(d(2027, 2, 28)));
        assert_eq!(d(2026, 12, 24).days_until(d(2027, 1, 27)), 34);
        assert_eq!(d(2026, 12, 24).to_string(), "2026-12-24");
    }

    #[test]
    fn date_arithmetic_at_the_edge_of_the_range_returns_an_error() {
        let last = CivilDate(NaiveDate::MAX);
        assert_eq!(last.succ(), Err(TimeError::OutOfRange));
        assert_eq!(last.checked_add_days(u32::MAX), Err(TimeError::OutOfRange));
        assert_eq!(last.checked_add_months(1), Err(TimeError::OutOfRange));
        assert_eq!(CivilDate(NaiveDate::MIN).pred(), Err(TimeError::OutOfRange));
        assert!(CivilDate::new(i32::MAX, 1, 1).is_err());
    }

    #[test]
    fn a_cycle_cannot_end_before_it_starts() {
        assert!(Cycle::new(d(2027, 1, 27), d(2026, 12, 24)).is_err());
        let one_day = c(d(2027, 1, 1), d(2027, 1, 1));
        assert_eq!(one_day.days(), 1);
        assert!(one_day.contains(d(2027, 1, 1)));
    }

    #[test]
    fn fiscal_year_cycles_must_be_contiguous() {
        let first = c(d(2026, 12, 24), d(2027, 1, 27));
        let second = c(d(2027, 1, 28), d(2027, 2, 24));
        let year = FiscalYear::new(2027, vec![first, second]).unwrap();
        assert_eq!(year.start(), Some(d(2026, 12, 24)));
        assert_eq!(year.end(), Some(d(2027, 2, 24)));

        // 28-Jul missing, as in the 2027 spreadsheet.
        let gap = FiscalYear::new(
            2027,
            vec![
                c(d(2027, 6, 26), d(2027, 7, 27)),
                c(d(2027, 7, 29), d(2027, 8, 28)),
            ],
        );
        assert!(matches!(gap, Err(TimeError::CycleGap { .. })));

        // 27-28 Aug in two cycles, as in the 2027 spreadsheet.
        let overlap = FiscalYear::new(
            2027,
            vec![
                c(d(2027, 7, 29), d(2027, 8, 28)),
                c(d(2027, 8, 27), d(2027, 9, 25)),
            ],
        );
        assert!(matches!(overlap, Err(TimeError::CyclesOverlap { .. })));

        let out_of_order = FiscalYear::new(2027, vec![second, first]);
        assert!(matches!(out_of_order, Err(TimeError::CyclesOverlap { .. })));
        assert_eq!(
            FiscalYear::new(2027, vec![]),
            Err(TimeError::EmptyFiscalYear)
        );
    }

    #[test]
    fn every_date_of_the_fiscal_year_maps_to_exactly_one_cycle() {
        let cycles = vec![
            c(d(2026, 12, 24), d(2027, 1, 27)),
            c(d(2027, 1, 28), d(2027, 2, 24)),
            c(d(2027, 2, 25), d(2027, 3, 26)),
        ];
        let year = FiscalYear::new(2027, cycles.clone()).unwrap();
        let mut day = d(2026, 12, 24);
        while day <= d(2027, 3, 26) {
            let index = year.cycle_index_of(day).unwrap();
            assert!(cycles[index].contains(day));
            assert_eq!(cycles.iter().filter(|c| c.contains(day)).count(), 1);
            day = day.succ().unwrap();
        }
        assert_eq!(year.cycle_of(d(2026, 12, 23)), None);
        assert_eq!(year.cycle_of(d(2027, 3, 27)), None);
    }
}
