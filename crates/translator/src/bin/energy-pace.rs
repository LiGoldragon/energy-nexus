//! `energy-pace <nexus socket> [Claude|Codex]`: the pace, in words.

use std::io;
use std::os::unix::net::UnixStream;

use datom_codec::Decimating;
use signal_energy_nexus::{Input, Output, Provider, Read_Data, Standing, Target};
use translator::Worded;
use translator_contract::Speaking;

fn read(socket: &str, provider: &Provider) -> io::Result<Read_Data> {
    let mut nexus = UnixStream::connect(socket)?;
    nexus.say(&Input::Read(provider.clone()))?;
    match nexus.hear()? {
        Output::Read(read) => Ok(read),
        other => Err(io::Error::other(other.word())),
    }
}
/// When the reading was read, and how long ago, in the system's zone; and why
/// it is not a new one.
fn when(read: &Read_Data) {
    let zone = jiff::tz::TimeZone::system();
    let local = |seconds: i64| match jiff::Timestamp::from_second(seconds) {
        Ok(instant) => instant
            .to_zoned(zone.clone())
            .strftime("%Y-%m-%d %H:%M %Z")
            .to_string(),
        Err(_) => format!("instant {seconds}"),
    };
    let at = read.reading.at.0 .0;
    let age = jiff::Timestamp::now().as_second().saturating_sub(at);
    let age = if age < 3_600 {
        format!("{} minutes", age / 60)
    } else {
        format!("{:.1} hours", age as f64 / 3_600.0)
    };
    let provider = &read.reading.provider;
    println!("{provider:?} read at {}, {age} ago.", local(at));
    if let Some(failure) = &read.failure_option {
        println!("{provider:?} could not be read since: {}.", failure.word());
    }
}
fn show(read: &Read_Data) {
    when(read);
    for window in &read.reading.window_vector {
        let days = window.duration.0 .0 as f64 / 1_440.0;
        let spent = format!(
            "{:?} {:?}: {}% used over {days} days",
            read.reading.provider, window.name, window.used.0 .0
        );
        let mut paces = read.pace_vector.iter();
        let Some(pace) = paces.find(|pace| pace.name == window.name) else {
            println!("{spent}; its reset is not named.");
            continue;
        };
        let target = match &pace.target {
            Target::Even => "evenly".into(),
            Target::SpendBy(spend) => format!(
                "{}% by {} hours before the window resets",
                spend.percent.0, spend.hours.0
            ),
        };
        // A Session spent out is a fault in the pace of work.
        let standing = match &pace.standing {
            Standing::Spent => "Spent, a fault in the pace of work".to_string(),
            other => format!("{other:?}"),
        };
        println!(
            "{spent}; target {target} expects {}% now, counted in useful hours; {standing}. \
             {} hours left, {} useful hours; {}% per useful hour from here.",
            pace.expected.0 .0,
            pace.hours_left.0 .0,
            pace.useful_left.0.float(),
            pace.per_useful_hour.0.float()
        );
    }
}

/// A provider with no reading is told, and the next is shown.
fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let (socket, providers) = match arguments[..] {
        [socket] => (socket, vec![Provider::Claude, Provider::Codex]),
        [socket, "Claude"] => (socket, vec![Provider::Claude]),
        [socket, "Codex"] => (socket, vec![Provider::Codex]),
        _ => {
            eprintln!("energy-pace <nexus socket> [Claude|Codex]");
            std::process::exit(2)
        }
    };
    let mut code = 0;
    for provider in providers {
        match read(socket, &provider) {
            Ok(read) => show(&read),
            Err(error) => {
                eprintln!("{provider:?} not read: {error}");
                code = 1;
            }
        }
    }
    std::process::exit(code)
}
