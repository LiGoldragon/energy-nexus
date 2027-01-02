//! Each emission, emitted, with the tuning as it is at that call.

use std::io;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use nexus::Unobserved;
use signal_energy_nexus::{failed, Cause, Failure, Recipient};
use signal_flow::{Call, Input, Message, Output, Send_Data};
use translator_contract::{Emittable, Resting, Speaking, PROGRAMS};

use crate::document::now;
use crate::tuning::Tuning;
use crate::{claude, codex, Delivery, Emission, Outcome, Send};

impl Tuning {
    /// How long one call to Codex, to Claude or to Flow waits for its answer.
    pub fn wait(&self) -> Duration {
        Duration::from_millis(self.timeout.0 as u64)
    }
}

impl Emittable for Emission {
    type Outcome = Outcome;

    fn emit(&self) -> Result<Outcome, Unobserved> {
        let tuning = PROGRAMS.read::<Tuning>();
        let tuned = || -> Result<&Tuning, Failure> {
            let words = |error: &io::Error| failed(Cause::Unreached(format!("tuning: {error}")));
            tuning.as_ref().map_err(words)
        };
        Ok(match self {
            Self::CodexRateLimits => {
                Outcome::CodexRateLimitsObserved(tuned().and_then(codex::rate_limits))
            }
            Self::CodexConsumeReset(reset) => Outcome::CodexResetConsumed(
                tuned().and_then(|tuning| codex::consume(tuning, reset)),
            ),
            Self::ClaudeUsage => Outcome::ClaudeUsageObserved(tuned().and_then(|tuning| {
                let (url, credentials) = (&tuning.claude.url.0, &tuning.claude.credentials.0);
                claude::claude_reading(url, credentials, now(), tuning.wait())
            })),
            Self::Send(send) => Outcome::ReminderSent(match &tuning {
                Ok(tuning) => send.send(&tuning.flow.0, tuning.wait()),
                Err(error) => Delivery::Unanswered(error.to_string()),
            }),
            Self::Spent(spent) => Outcome::FaultSent(match &tuning {
                Ok(tuning) => forward(
                    &spent.recipient,
                    &format!(
                        "Energy {:?} Session is spent out: a fault in the pace of work.",
                        spent.provider
                    ),
                    &tuning.flow.0,
                    tuning.wait(),
                ),
                Err(error) => Delivery::Unanswered(error.to_string()),
            }),
        })
    }
}

impl Send {
    /// One notice to its recipient, said to the Flow Nexus at `flow`.
    fn send(&self, flow: &str, wait: Duration) -> Delivery {
        let notice = format!("Energy {:?} is {:?}.", self.provider, self.level);
        forward(&self.recipient, &notice, flow, wait)
    }
}
fn forward(recipient: &Recipient, notice: &str, flow: &str, wait: Duration) -> Delivery {
    let Recipient(address) = recipient.clone();
    let call = Call {
        flow_id_option: None,
        input: Input::Send(Send_Data {
            address,
            message: Message::Notice(notice.into()),
        }),
    };
    let answered = UnixStream::connect(flow).and_then(|mut flow| {
        flow.set_read_timeout(Some(wait))?;
        flow.say(&call)?;
        flow.hear()
    });
    match answered {
        Ok(Output::Sent(_)) => Delivery::Sent,
        Ok(output) => Delivery::Untaken(output),
        Err(error) => Delivery::Unanswered(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use signal_energy_nexus::{Level, Provider};
    use signal_flow::{Address, Domain, Role};
    use std::os::unix::net::UnixListener;
    use translator::Worded;

    fn reminder() -> (Address, Send) {
        let address = Address {
            role: Role("Code".into()),
            domain: Domain("Energy".into()),
        };
        let send = Send {
            recipient: Recipient(address.clone()),
            provider: Provider::Codex,
            level: Level::Low,
        };
        (address, send)
    }
    #[test]
    fn a_reminder_is_one_notice_and_what_flow_answers_is_told() {
        let directory = tempfile::tempdir().unwrap();
        let flow = directory.path().join("nexus");
        let (address, send) = reminder();
        let sent = || send.send(flow.to_str().unwrap(), Duration::from_secs(5));
        assert!(matches!(sent(), Delivery::Unanswered(_)), "no Flow there");
        let listener = UnixListener::bind(&flow).unwrap();
        for (answer, delivery) in [
            ("Sent.k7p2", "Sent"),
            ("Down.{ Code Energy }", "Untaken.Down.{ Code Energy }"),
            ("Refused.Untuned", "Untaken.Refused.Untuned"),
        ] {
            let listener = listener.try_clone().unwrap();
            let flow = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let call: Call = stream.hear().unwrap();
                stream.say(&Output::read(answer).unwrap()).unwrap();
                call
            });
            assert_eq!(sent().word(), delivery);
            let Input::Send(said) = flow.join().unwrap().input else {
                panic!("a Send")
            };
            assert_eq!(said.address, address);
            assert_eq!(said.message, Message::Notice("Energy Codex is Low.".into()));
        }
    }
    #[test]
    fn the_programs_read_as_tuned() {
        let tuning = Tuning::read(crate::INITIAL_TUNING).unwrap();
        assert_eq!(tuning.wait(), Duration::from_secs(30));
        assert_eq!(tuning.codex.0.word_vector.len(), 1);
    }
}
