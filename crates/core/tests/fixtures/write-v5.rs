//! Written against energy-nexus c827bd9 using its own lock, as a daemon example.
use std::path::Path;

use energy_nexus_core::{Configuring, Memory, Remembering};
use energy_nexus_translator::{ClaudeCredentials, CodexProgram, FlowProgram, Programs};
use energy_nexus_wire::Persisted;
use meta_signal_energy_nexus::Set;
use signal_energy_nexus::{
    Allowed, At, Baseline, Faculty, Instant, Level, Percent, Provider, Reading, Recipient, Reminder,
};

fn main() {
    let directory = std::env::args().nth(1).unwrap();
    let directory = Path::new(&directory);
    let now = Instant(1_800_000_000);
    let mut memory = Memory::default();
    memory.remember(Reading {
        provider: Provider::Codex,
        allowed: Allowed(true),
        window_vector: Vec::new(),
        reset_vector: Vec::new(),
        at: At(now.clone()),
    });
    memory
        .configure(Set::Baseline(Baseline(Percent(87))), now.clone())
        .unwrap();
    memory
        .configure(
            Set::Reminder(Reminder {
                provider: Provider::Codex,
                level: Level::Low,
                recipient: Recipient(Faculty {
                    role: flow_ethos::Role::Code,
                    domain: flow_ethos::OpenEnum::named("energyNexus", ()).unwrap(),
                }),
            }),
            now,
        )
        .unwrap();
    memory.save(&directory.join("energy.rkyv")).unwrap();
    Programs {
        codex_program: CodexProgram(Some("/fixture/bin/codex".into())),
        flow_program: FlowProgram(Some("/fixture/bin/retired-flow".into())),
        claude_credentials: ClaudeCredentials(Some("/fixture/claude-credentials.json".into())),
    }
    .save(&directory.join("energy-translator.rkyv"))
    .unwrap();
}
