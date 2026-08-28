// Prints console output in the form of:
// January 2021
//                | 01 (Mon) | 02 (Tue) | 03 (Wed)
// some_activity  |    X     |          |    X
// other_activity |          |    X     |

use std::error::Error;
use chrono::{Date, Datelike, Month, NaiveDate, TimeZone, Utc};
use num_traits::cast::FromPrimitive;
use clap::Clap;
use entries::{Entry, EntryCore};
use pager::Pager;
use super::Subcommand;
use crate::entries;

/// Counts all entries within a given time frame.
/// You can specify multiple filters to further narrow down the result.
/// If no time frame is specified, shows the last thirty days.
#[derive(Clap, Debug)]
pub struct Calendar {
    /// Only count entries where this string can be found
    /// in its activity, project, tags, or comment.
    #[clap(short, long)]
    string: Option<String>,
    /// Only count entries containing this substring in its comment.
    #[clap(short = 'c', long)]
    comment: Option<String>,
    /// Displays all months of the current year.
    #[clap(short = 'y', long, conflicts_with_all = &["limit", "all"])]
    year: bool,
    /// Displays all months.
    #[clap(short = 'a', long, conflicts_with_all = &["limit", "year"])]
    all: bool,
    /// Only displays the last n months.
    #[clap(short, long, default_value = "0", conflicts_with_all = &["all", "year"])]
    limit: u32,
    /// Prints the entries without a pager. Note that this may flood your terminal.
    #[clap(short = 'P', long)]
    no_pager: bool,
    /// An activity and optionally project and tags in the format of
    /// `<activity>[:<project>] [+<tag>...]` to filter the entries.
    ///
    /// Activity and project are always fully matched while the tags
    /// allow partial matches.
    activity_project_tags: Vec<String>
}

impl Subcommand for Calendar {
    fn run(&self) -> Result<(), Box<dyn Error>> {
        let entries = entries::read_all().unwrap_or_else(|_| Vec::<Entry>::new());

        if entries.is_empty() {
            println!("No entries yet!");
            return Ok(());
        }

        if self.to() <= self.from() {
            return Err(clap::Error::with_description(String::from("The start point must be smaller than the end point."), clap::ErrorKind::InvalidValue).into());
        }

        let calendar = self.collect_calendar(&entries);
        self.print_results(&calendar);

        Ok(())
    }
}

struct Day {
    date: NaiveDate,
    count: u32
}

impl Day {
    pub fn new(date: NaiveDate) -> Self {
        Day {
            date: date,
            count: 0
        }
    }
}

type Days = Vec<Day>;

fn subtract_months(date: &Date<Utc>, months: u32) -> Date<Utc> {
    let month = date.month0();
    // let month_delta = month - months;
    let year_delta = (months as f32 / 12.0).floor() as u32;
    
    date.with_year(date.year() + year_delta as i32)
        .and_then(|d| d.with_month0(month - (year_delta * 12)))
        .unwrap()
}

impl Calendar {
    fn from(&self) -> Date<Utc> {
        if self.all {
            return Utc.timestamp(0, 0).date();
        }

        let today = Utc::today();

        if self.year {
            return today.with_ordinal(1).unwrap();
        }

        if self.limit > 0 {
            return subtract_months(&today.with_day(1).unwrap(), self.limit - 1);
        }

        return today.with_day(1).unwrap();
    }

    fn to(&self) -> Date<Utc> {
        Utc::today()
    }

    fn collect_calendar(&self, entries: &[Entry]) -> Days {
        let entry_core = self.activity_project_tags.join(" ").parse::<EntryCore>().unwrap();
        let to = self.to().naive_local();
        let from = self.from().naive_local();

        let mut days = Days::new();
        let &mut current_day = &mut Day::new(NaiveDate::from_yo(1970, 1));

        for entry in entries.iter().rev() {
            let date = entry.from.date().naive_local();
    
            if !entry.complete() || !entry.valid() || entry.is_filtered(&entry_core, &self.string, &self.comment) {
                continue;
            }

            if current_day.date != date {
                if date < from {
                    break;
                }
    
                if to < date {
                    continue;
                }

                days.push(Day::new(date));
                current_day = days.last_mut().unwrap();
            }

            current_day.count += 1;
        }

        days
    }

    fn print_results(&self, calendar: &Days) {
        if !self.no_pager {
            Pager::new().setup();
        }

        let month: Option<Month> = Option::None;
        let year: i32 = 0;

        for day in calendar {
            let day_year = day.date.year();
            let day_month = Month::from_u32(day.date.month());

            if day_year != year || day_month != month {
                month = day_month;
                year = day_year;

                let last_day = last_day_of_month(year, day.date.month());

                print!("{} {}\n|", month.unwrap().name(), &year);

                for n in 1..=last_day {
                    print!(" {:>1} |", n);
                }
            }
        }
    }
}

fn last_day_of_month(year: i32, month: u32) -> u32 {
    NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap_or(NaiveDate::from_ymd(year + 1, 1, 1)).pred().day()
}
