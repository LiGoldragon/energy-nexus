//! A flight belongs to the observation, not the socket. Read callers that
//! arrive before that observation is finished share its exact answer; a new
//! question after completion always asks again (unless Retry-After applies).
use super::*;
use signal_energy_nexus::{Name, Reading};
use std::sync::mpsc::{channel, Sender};

#[derive(Default)]
pub(super) struct Questions(Mutex<Vec<(Provider, Vec<Sender<Output>>)>>);

impl Questions {
    pub(super) fn ask(&self, shared: &Mutex<Nexus>, provider: Provider) -> io::Result<Output> {
        let (give, receive) = channel();
        let leader = {
            let mut flights = self.0.lock().unwrap();
            if let Some((_, waiting)) = flights.iter_mut().find(|(name, _)| name == &provider) {
                waiting.push(give);
                false
            } else {
                flights.push((provider.clone(), vec![give]));
                true
            }
        };
        if leader {
            let mut held = hold(shared);
            // The automatic reader may have answered the questions already.
            if self
                .0
                .lock()
                .unwrap()
                .iter()
                .any(|(name, _)| name == &provider)
            {
                let answer = held.read(provider.clone());
                let Nexus { expiry, memory, .. } = &mut *held;
                expiry.schedule(memory, now());
                self.answer(&provider, answer);
            }
        }
        receive.recv().map_err(io::Error::other)
    }

    pub(super) fn answer(&self, provider: &Provider, answer: Output) {
        let mut flights = self.0.lock().unwrap();
        if let Some(index) = flights.iter().position(|(name, _)| name == provider) {
            let (_, waiting) = flights.swap_remove(index);
            for sender in waiting {
                let _ = sender.send(answer.clone());
            }
        }
    }
}

fn spent(reading: &Reading) -> Option<&signal_energy_nexus::Window> {
    reading
        .window_vector
        .iter()
        .find(|window| window.name == Name::Session && window.used.0 .0 >= 100)
}

impl Nexus {
    pub(super) fn fault(&self, reading: &Reading, previous: Option<&Reading>) {
        if spent(reading).is_none() {
            return;
        }
        if let Some(window) = previous.and_then(spent) {
            // Where an end was not named, the transition back to normal use
            // or a different named end is the only evidence of a new session.
            if window.resets.0.map_or_else(
                || spent(reading).is_some_and(|current| current.resets.0.is_none()),
                |end| end.0 > reading.at.0 .0,
            ) {
                return;
            }
        }
        let mut recipients = vec![];
        for reminder in &self.memory.configuration.reminder_vector {
            if reminder.provider == reading.provider && !recipients.contains(&reminder.recipient) {
                recipients.push(reminder.recipient.clone());
                let result = self.emit(Emission::Spent(energy_nexus_emission::Spent {
                    recipient: reminder.recipient.clone(),
                    provider: reading.provider.clone(),
                }));
                if !matches!(result, Ok(Emitted::FaultSent(Delivery::Sent))) {
                    eprintln!("Session: {result:?}");
                }
            }
        }
    }

    pub(super) fn fresh(&mut self, provider: &Provider) -> Result<Reading, Refused> {
        if let Some((_, until, failure)) = self
            .withheld
            .iter()
            .find(|(name, until, _)| name == provider && *until > now())
        {
            let mut failure = failure.clone();
            failure.retry_after.0 = Some(signal_energy_nexus::Seconds(until.saturating_sub(now())));
            return Err(Refused::ProviderDown(failure));
        }
        self.withheld.retain(|(name, _, _)| name != provider);
        match self.attempt(Operation::Reading(provider.clone())) {
            Outcome::Read(reading) => Ok(reading),
            other => {
                let reason = refused(other);
                if let Refused::ProviderDown(failure) = &reason {
                    if let Some(seconds) = failure.retry_after.0 {
                        self.withheld.push((
                            provider.clone(),
                            now().saturating_add(seconds.0),
                            failure.clone(),
                        ));
                    }
                }
                Err(reason)
            }
        }
    }
}
