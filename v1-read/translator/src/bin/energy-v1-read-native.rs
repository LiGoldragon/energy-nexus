use energy_v1_read_contract::{Emission, Emittable, Input, Outcome, Output, Store};
use energy_v1_read_translator::{decode, encode, NativeReply, MAX_TEXT};
use serde_json::json;
use signal::Contracted;
use signal_energy_nexus::Decimating;
use std::error::Error;
use std::io::{self, Read};

fn stdin() -> Result<String, Box<dyn Error>> {
    let mut text = String::new();
    io::stdin().take(MAX_TEXT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_TEXT {
        return Err("oversize exchange input".into());
    }
    Ok(text)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or("native tool command")?;
    match command.as_str() {
        "contract" => println!("{:?}", Input::contract_digest()),
        "emission" | "observe" => {
            let text = args.next().ok_or("actor emission Datom")?;
            let Emission::CodexRateLimits(emission) = decode(&text)?;
            let id = emission.attempt.operation_id.0;
            let rpc = emission.attempt.rpc_id.0;
            if id <= 0 || rpc != id % ((1_i64 << 53) - 2) + 2 {
                return Err("emission has an invalid attempt correlation".into());
            }
            if command == "emission" {
                println!(
                    "{}",
                    json!({
                        "operation": emission.attempt.operation_id.0,
                        "rpc": emission.attempt.rpc_id.0,
                        "route": format!("{:?}", emission.attempt.codex_route),
                    })
                );
            } else {
                let observed_at = args.next().ok_or("observation epoch")?.parse()?;
                let raw = stdin()?;
                let outcome = emission.emit(&NativeReply {
                    json: &raw,
                    observed_at,
                });
                println!("{}", encode(&Outcome::CodexRateLimitsObserved(outcome)));
            }
        }
        "output" => match decode::<Output>(stdin()?.trim_end())? {
            Output::Refused(reason) => println!("{}", json!({"refused": format!("{reason:?}")})),
            Output::Read(read) => println!(
                "{}",
                json!({
                    "provider": format!("{:?}", read.reading.provider),
                    "allowed": read.reading.allowed.0,
                    "at": read.reading.at.0.0,
                    "windows": read.reading.window_vector.iter().map(|w| json!({
                        "name": format!("{:?}", w.name),
                        "used_percent": w.used.0.0,
                        "resets_at_epoch_seconds": w.resets.0.0,
                        "duration_minutes": w.duration.0.0,
                    })).collect::<Vec<_>>(),
                    "credits": read.reading.reset_vector.iter().map(|credit| json!({
                        "status": format!("{:?}", credit.reset_status),
                        "expires_at_epoch_seconds": credit.expires.0.0,
                    })).collect::<Vec<_>>(),
                    "pace": read.pace_vector.iter().map(|p| json!({
                        "name": format!("{:?}", p.name),
                        "target": format!("{:?}", p.target),
                        "expected_percent": p.expected.0.0,
                        "used_percent": p.used.0.0,
                        "standing": format!("{:?}", p.standing),
                        "hours_left": p.hours_left.0.0,
                        "useful_hours_left": p.useful_left.0.float(),
                        "percent_per_useful_hour": p.per_useful_hour.0.float(),
                    })).collect::<Vec<_>>(),
                })
            ),
        },
        "store" => {
            let value = decode::<Option<Store>>(stdin()?.trim_end())?;
            println!("{}", encode(&value));
        }
        _ => return Err("expected contract, emission, observe, output or store".into()),
    }
    if args.next().is_some() {
        return Err("unexpected native tool argument".into());
    }
    Ok(())
}
