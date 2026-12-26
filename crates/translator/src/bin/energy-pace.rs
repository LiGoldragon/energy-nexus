use datom_codec::{Actualizing, Potential};
use energy_nexus_translator::cli::configured_place;
use energy_nexus_translator::{budget, compact, TextClienting};
use energy_nexus_wire::Place;
use signal_energy_nexus::{
    Decimating, Output, Provider, Read_Data, Standing, Target, TurnEndSubscription,
};

fn read(place: &Place, provider: &Provider) -> Result<Read_Data, String> {
    let mut answer = String::new();
    place.request(&format!("Read.{provider:?}"), false, |text| answer = text)?;
    match Potential::<Output>::from(answer.as_str()).actualize(&mut budget()) {
        Ok(Output::Read(read)) => Ok(read),
        _ => Err(answer),
    }
}

/// When the reading was read, and how long ago, in the system's zone; and
/// what the answer says of it: why it is not a new one, and whether Flow's
/// turn ends reach the Nexus.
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
        println!(
            "{provider:?} could not be read since: {}.",
            compact(failure)
        );
    }
    match &read.turn_end_subscription {
        TurnEndSubscription::Held => {}
        TurnEndSubscription::Absent => {
            println!("Flow is away: no turn end reaches Energy.")
        }
        TurnEndSubscription::Mismatched(mismatch) => println!(
            "Flow has refused Energy's turn-end subscription since {}, contract mismatch \
             (Flow {}, Energy {}): no turn end reaches Energy.",
            local(mismatch.since.0 .0),
            mismatch.flow_contract.0 .0,
            mismatch.own_contract.0 .0
        ),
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
            "{spent}; target {target} expects {}% now, counted in useful hours; {standing:?}. \
             {} hours left, {} useful hours; {}% per useful hour from here.",
            pace.expected.0 .0,
            pace.hours_left.0 .0,
            pace.useful_left.0.float(),
            pace.per_useful_hour.0.float()
        );
    }
}

/// `energy-pace [Claude|Codex]`: no place is typed; it is the
/// configuration's, `$XDG_CONFIG_HOME/nexus/energy-nexus.datom`. A provider
/// with no reading is told, and the next is shown.
fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let providers = match arguments.as_slice() {
        [] => vec![Provider::Claude, Provider::Codex],
        [only] if only == "Claude" => vec![Provider::Claude],
        [only] if only == "Codex" => vec![Provider::Codex],
        _ => {
            eprintln!("usage: energy-pace [Claude|Codex]; the place is read from $XDG_CONFIG_HOME/nexus/energy-nexus.datom");
            std::process::exit(2)
        }
    };
    let place = configured_place();
    let mut code = 0;
    for provider in providers {
        match read(&place, &provider) {
            Ok(read) => show(&read),
            Err(answer) => {
                eprintln!("{provider:?} not read: {}", answer.trim());
                code = 1;
            }
        }
    }
    std::process::exit(code)
}
