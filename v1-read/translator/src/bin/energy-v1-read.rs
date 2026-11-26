use energy_nexus_wire::Framing;
use energy_v1_read_contract::{CodexRoute, Emission, Input, Outcome, Pipes, Reply, Request};
use energy_v1_read_translator::{decode, encode, MAX_TEXT};
use signal::{ByteViewable, Contracted, HandshakeReceipt, Restorable, Signal, Signalizable};
use std::error::Error;
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};

struct ActorProcess(Child);

impl Drop for ActorProcess {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn receive(stream: &mut impl Framing) -> Result<Reply, Box<dyn Error>> {
    Signal::<Reply>::from(stream.read_frame()?)
        .restore()
        .map_err(|_| "invalid actor reply".into())
}

fn send(stream: &mut impl Framing, request: Request) -> Result<(), Box<dyn Error>> {
    let frame = request.signalize().map_err(|_| "encode actor request")?;
    stream.write_frame(frame.bytes())?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let actor = args
        .next()
        .ok_or("usage: energy-v1-read ACTOR STATE COMMAND [DATOM]")?;
    let state = args.next().ok_or("actor state")?;
    let command = args.next().ok_or("command")?;
    let request = match command.as_str() {
        "install" => Request::Install(decode::<CodexRoute>(&args.next().ok_or("typed route")?)?),
        "read" => Request::Invoke(decode::<Input>(&args.next().ok_or("ordinary input")?)?),
        "inspect" => Request::Inspect,
        _ => return Err("expected install, read or inspect".into()),
    };
    if args.next().is_some() || !std::path::Path::new(&actor).is_absolute() {
        return Err("expected an exact absolute actor binary and no extra arguments".into());
    }
    let mut child = ActorProcess(
        Command::new(actor)
            .arg(state)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?,
    );
    let mut input = child.0.stdin.take().ok_or("actor stdin")?;
    let mut output = child.0.stdout.take().ok_or("actor stdout")?;
    let mut stream = Pipes(&mut output, &mut input);
    let greeting = Input::greeting()
        .signalize()
        .map_err(|_| "encode greeting")?;
    stream.write_frame(greeting.bytes())?;
    let receipt = Signal::<HandshakeReceipt>::from(stream.read_frame()?)
        .restore()
        .map_err(|_| "invalid greeting receipt")?;
    if receipt != HandshakeReceipt::Greeted(Input::contract_digest()) {
        return Err("private ordinary Signal contract mismatch".into());
    }
    send(&mut stream, request)?;
    let mut reply = receive(&mut stream)?;
    if let Reply::Emitted(emission) = reply {
        // A real generated emission from this child, after the actor has
        // persisted Pending. The response line belongs to this same pipe.
        println!("{}", encode(&Emission::CodexRateLimits(emission)));
        io::stdout().flush()?;
        let mut text = String::new();
        io::stdin().take(MAX_TEXT + 1).read_to_string(&mut text)?;
        let text = text.trim_end_matches(['\r', '\n']);
        if !text.is_empty() {
            match (text.lines().count(), decode::<Outcome>(text)) {
                (1, Ok(returned)) => send(&mut stream, Request::Return(returned))?,
                _ => eprintln!("return not forwarded: exactly one generated outcome required"),
            }
        }
        drop(input);
        reply = receive(&mut Pipes(&mut output, io::sink()))?;
    }
    // The actor logs its commit before writing this frame. It does not
    // wait on the CLI to acknowledge a completed request.
    let pid = child.0.id();
    let status = child.0.wait()?;
    eprintln!("actor-reaped pid={pid} status={status}");
    if !status.success() {
        return Err("actor exited unsuccessfully".into());
    }
    match reply {
        Reply::Answered(output) => println!("{}", encode(&output)),
        Reply::Inspected(state) => println!("{}", encode(&state)),
        Reply::Installed | Reply::InstallRefused => println!("{}", encode(&reply)),
        Reply::Emitted(_) => return Err("actor emitted twice".into()),
    }
    Ok(())
}
