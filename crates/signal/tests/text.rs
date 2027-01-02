//! The vocabulary, written as the Vision writes it.

use signal_energy_nexus::*;
use translator::Worded;

/// Reads as a value, and is written as it was read.
fn held<T: Worded>(text: &str) -> T {
    let value = T::read(text).unwrap_or_else(|error| panic!("{text}: {}", error.word()));
    assert_eq!(value.word(), text);
    value
}

#[test]
fn a_reminder_names_its_address_in_flow() {
    let reminder: Reminder = held("{ Codex Low { Code Energy } }");
    let Recipient(address) = reminder.recipient;
    assert_eq!(address.role, signal_flow::Role("Code".into()));
    held::<Reminder>("{ Claude Out { Code test } }");
}

#[test]
fn a_read_is_answered_with_its_pace() {
    let output: Output = held(
        "Read.{ { Codex Some.True [ { Week 35 Some.1795054860 10080 } ] Some.[] 1794610200 } \
         [ { Codex Week Even 25 35 Over 124 83.5 0.78 } ] None None }",
    );
    let Output::Read(read) = output else {
        panic!("a Read")
    };
    assert_eq!(read.pace_vector[0].standing, Standing::Over);
    held::<Target>("SpendBy.{ 48 80 }");
}

#[test]
fn a_span_an_override_and_a_zone_read_as_the_vision_writes_them() {
    let span: Span = held("{ [ Saturday Sunday ] 9 13 50 }");
    assert_eq!(span.weekday_vector, [Weekday::Saturday, Weekday::Sunday]);
    let stretch: Override = held("{ 1794859200 1794866400 0 }");
    assert_eq!(stretch.until, Until(Instant(1_794_866_400)));
    held::<TimeZone>("America/Mexico_City");
}
