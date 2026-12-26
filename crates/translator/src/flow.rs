//! Flow's turn ends, held for the daemon across Flow going and coming back.
//!
//! The translator subscribes to the Flow Nexus at the place, `Observe.TurnEnds`
//! on its ordinary socket, and hands each frame to the daemon. When Flow
//! goes, the subscription closes and Energy keeps running: the daemon is told
//! `Down` on its connection, which stays open, and the translator waits for Flow's socket to appear in the place's runtime
//! directory, watched by inotify. It subscribes again on that event, and the
//! new opening (the last turn end on each provider) reaches the daemon as the
//! first one did at start. Nothing is tried on a timer: the watch is armed
//! before Flow is first looked for, so a socket made at any later moment is
//! an event, and every connection attempt after the first follows one.
//!
//! Every subscription greets first, as signal-flow requires of an
//! ordinary connection: the translator writes signal-flow's `Handshake`,
//! reads the receipt, and writes its query only on `Greeted` naming the
//! digest of the contract it was built with. Any other answer is a typed
//! `SubscriptionFailure` and the connection is closed with no query sent.
//! A failure that is Flow speaking another contract is told to the daemon,
//! `TurnEndsRefused.ContractMismatch`, since no turn end will reach it
//! until a Flow of this contract places its socket.
use crate::{turn_end_outcome, FlowFraming, JOURNAL};
use energy_nexus_emission::Output as EmissionOutput;
use energy_nexus_wire::Framing;
use nix::sys::epoll::{Epoll, EpollCreateFlags, EpollEvent, EpollFlags, EpollTimeout};
use nix::sys::inotify::{AddWatchFlags, InitFlags, Inotify};
use running_flow as signal_flow;
use signal::{ByteViewable, Signalizable};
use signal_energy_nexus::{ContractMismatch, FlowContract, Instant, OwnContract, Since};
use signal_flow::Contracted;
use std::ffi::OsString;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Why one subscription was not opened. Each is a failed attempt; the
/// relay waits for the next event of Flow's socket.
#[derive(Debug)]
pub enum SubscriptionFailure {
    /// The socket could not be reached, or a frame could not be written or
    /// read on it.
    Transport(std::io::Error),
    /// Flow answered the greeting with `ContractMismatch`: its contract is
    /// not this translator's. It carries Flow's own digest.
    GreetingRefused(signal_flow::ContractDigest),
    /// Flow answered `Greeted` naming a contract other than this
    /// translator's.
    GreetedAnotherContract(signal_flow::ContractDigest),
    /// Flow's answer to the greeting is no `HandshakeReceipt`.
    ReceiptUnreadable(String),
    /// A read of Flow's answer to the greeting waited this long and got no
    /// byte. No query was sent.
    GreetingUnanswered(Duration),
}
impl From<std::io::Error> for SubscriptionFailure {
    fn from(error: std::io::Error) -> Self {
        Self::Transport(error)
    }
}
impl SubscriptionFailure {
    /// Flow's contract digest, where the failure is Flow speaking a contract
    /// other than this translator's.
    pub fn flow_contract(&self) -> Option<signal_flow::ContractDigest> {
        match self {
            Self::GreetingRefused(digest) | Self::GreetedAnotherContract(digest) => Some(*digest),
            Self::Transport(_) | Self::ReceiptUnreadable(_) | Self::GreetingUnanswered(_) => None,
        }
    }
}
impl std::fmt::Display for SubscriptionFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(error) => write!(formatter, "{error}"),
            Self::GreetingRefused(digest) => {
                write!(
                    formatter,
                    "ordinary greeting refused, Flow's contract is {digest:?}"
                )
            }
            Self::GreetedAnotherContract(digest) => {
                write!(formatter, "Flow greeted with another contract: {digest:?}")
            }
            Self::ReceiptUnreadable(reason) => {
                write!(formatter, "Flow's greeting receipt is unreadable: {reason}")
            }
            Self::GreetingUnanswered(wait) => write!(
                formatter,
                "Flow sent no byte of the greeting receipt for {wait:?}"
            ),
        }
    }
}

/// Writes signal-flow's greeting and reads the receipt: Ok on `Greeted`
/// naming the digest of the contract this translator was built with. Each
/// read of the receipt waits at most `wait`; the whole handshake has no
/// deadline.
pub trait GreetsFlowNexus {
    fn greet_flow(&mut self, wait: Duration) -> Result<(), SubscriptionFailure>;
}
impl GreetsFlowNexus for UnixStream {
    fn greet_flow(&mut self, wait: Duration) -> Result<(), SubscriptionFailure> {
        let greeting = rkyv::to_bytes::<rkyv::rancor::Error>(&signal_flow::Input::greeting())
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        self.write_flow_frame(&greeting)?;
        self.set_read_timeout(Some(wait))?;
        let frame = match self.read_flow_frame() {
            Ok(frame) => frame,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err(SubscriptionFailure::GreetingUnanswered(wait))
            }
            Err(error) => return Err(error.into()),
        };
        self.set_read_timeout(None)?;
        match rkyv::from_bytes::<signal_flow::HandshakeReceipt, rkyv::rancor::Error>(&frame) {
            Ok(signal_flow::HandshakeReceipt::Greeted(digest))
                if digest == signal_flow::Input::contract_digest() =>
            {
                Ok(())
            }
            Ok(signal_flow::HandshakeReceipt::Greeted(digest)) => {
                Err(SubscriptionFailure::GreetedAnotherContract(digest))
            }
            Ok(signal_flow::HandshakeReceipt::ContractMismatch(digest)) => {
                Err(SubscriptionFailure::GreetingRefused(digest))
            }
            Err(error) => Err(SubscriptionFailure::ReceiptUnreadable(error.to_string())),
        }
    }
}

/// Opens the subscription on Flow's socket: one connection, the greeting on
/// it, and the `Observe.TurnEnds` query once Flow has greeted.
pub trait SubscribesToFlow: Send + 'static {
    fn subscribe(&self, socket: &Path) -> Result<UnixStream, SubscriptionFailure>;
}
/// The subscription as Flow takes it: the greeting,
/// whose receipt each read waits for `wait`, then `Observe.TurnEnds`.
pub struct ObserveTurnEnds {
    pub wait: Duration,
}
impl SubscribesToFlow for ObserveTurnEnds {
    fn subscribe(&self, socket: &Path) -> Result<UnixStream, SubscriptionFailure> {
        let query = signal_flow::Input::Observe(signal_flow::ObserveSelection::TurnEnds);
        let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&query)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        let mut flow = UnixStream::connect(socket)?;
        flow.greet_flow(self.wait)?;
        flow.write_flow_frame(&bytes)?;
        Ok(flow)
    }
}

/// One notice to one recipient through the Flow Nexus at the place: Signal
/// on Flow's socket, as the subscription is, never text through a program.
/// A connection of its own carries the greeting, one `Send` and Flow's one
/// answer; `SendAccepted` is the notice admitted.
pub struct Notice {
    pub recipient: signal_energy_nexus::Recipient,
    pub text: String,
}

/// Energy's stored faculty names predate Flow's capitalized variant words.
fn running_word<E: running_flow_ethos::OpenEnum<Carried = ()>>(
    word: &str,
) -> Result<E, running_flow_ethos::OpenEnumRefusal> {
    let mut word = word.to_owned();
    if let Some(initial) = word.get_mut(..1) {
        initial.make_ascii_uppercase();
    }
    E::named(&word, ())
}

/// Why Flow did not admit a notice.
#[derive(Debug)]
pub enum NoticeFailure {
    /// The stored recipient's words cannot be read as Flow variant names.
    Recipient(running_flow_ethos::OpenEnumRefusal),
    /// The connection was not greeted: Flow absent, or on another contract.
    Ungreeted(SubscriptionFailure),
    /// The `Send` was not written, or no answer was read within the wait.
    Unanswered(String),
    /// Flow answered, and the answer is not an admission.
    NotAdmitted(String),
}
impl std::fmt::Display for NoticeFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Recipient(failure) => write!(formatter, "recipient word refused: {failure:?}"),
            Self::Ungreeted(failure) => write!(formatter, "not greeted: {failure}"),
            Self::Unanswered(reason) => write!(formatter, "unanswered: {reason}"),
            Self::NotAdmitted(answer) => write!(formatter, "not admitted: {answer}"),
        }
    }
}
/// Sends itself to the Flow Nexus on its ordinary socket. Each read of
/// Flow's answers, the greeting's receipt and the answer to the `Send`,
/// waits at most `wait`.
pub trait NotifiesFlow {
    fn notify(&self, socket: &Path, wait: Duration) -> Result<(), NoticeFailure>;
}
impl NotifiesFlow for Notice {
    fn notify(&self, socket: &Path, wait: Duration) -> Result<(), NoticeFailure> {
        use flow_ethos::OpenEnum as _;
        let faculty = &self.recipient.0;
        let send = signal_flow::Input::Send(signal_flow::TargetedRequest {
            target: signal_flow::Target::Named(signal_flow::Faculty {
                role: running_word(faculty.role.variant_name())
                    .map_err(NoticeFailure::Recipient)?,
                domain: running_word(faculty.domain.variant_name())
                    .map_err(NoticeFailure::Recipient)?,
            }),
            sendable_request: signal_flow::SendableRequest::Notice(self.text.clone()),
        });
        let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&send)
            .map_err(|error| NoticeFailure::Unanswered(error.to_string()))?;
        let mut flow =
            UnixStream::connect(socket).map_err(|error| NoticeFailure::Ungreeted(error.into()))?;
        flow.greet_flow(wait).map_err(NoticeFailure::Ungreeted)?;
        let unanswered = |error: std::io::Error| NoticeFailure::Unanswered(error.to_string());
        flow.write_flow_frame(&bytes).map_err(unanswered)?;
        flow.set_read_timeout(Some(wait)).map_err(unanswered)?;
        let frame = flow.read_flow_frame().map_err(unanswered)?;
        match rkyv::from_bytes::<signal_flow::Output, rkyv::rancor::Error>(&frame) {
            Ok(signal_flow::Output::SendAccepted(_)) => Ok(()),
            Ok(answer) => Err(NoticeFailure::NotAdmitted(format!("{answer:?}"))),
            Err(error) => Err(NoticeFailure::Unanswered(error.to_string())),
        }
    }
}

/// The watch on Flow's socket in the place's runtime directory. It names
/// the socket moved to its name (`IN_MOVED_TO`) and nothing else: every
/// Nexus at a place makes its socket under a temporary name and renames it
/// to its name once it listens, so that event is Flow's socket listening.
/// Flow places it so from 0.53.3, the first Flow at a place.
pub struct FlowWatch {
    inotify: Inotify,
    socket: PathBuf,
    name: OsString,
}
/// What one batch of the watch's events says.
#[derive(Debug, PartialEq, Eq)]
pub enum Watched {
    /// Flow's socket was moved to its name.
    Appeared,
    /// Only other files changed.
    Other,
    /// The directory is gone or the watch was removed: nothing more will come.
    Lost,
}
impl FlowWatch {
    /// Arms the watch on the socket's directory.
    pub fn arm(socket: PathBuf) -> std::io::Result<Self> {
        let directory = socket
            .parent()
            .ok_or_else(|| std::io::Error::other("Flow's socket has no directory"))?
            .to_owned();
        let name = socket
            .file_name()
            .ok_or_else(|| std::io::Error::other("Flow's socket has no name"))?
            .to_owned();
        let inotify = Inotify::init(InitFlags::IN_CLOEXEC | InitFlags::IN_NONBLOCK)?;
        inotify.add_watch(
            &directory,
            AddWatchFlags::IN_MOVED_TO
                | AddWatchFlags::IN_DELETE_SELF
                | AddWatchFlags::IN_MOVE_SELF
                | AddWatchFlags::IN_ONLYDIR,
        )?;
        Ok(Self {
            inotify,
            socket,
            name,
        })
    }
    pub fn socket(&self) -> &Path {
        &self.socket
    }
    /// Takes the events queued now; called when the watch is readable.
    fn take(&self) -> Watched {
        let events = match self.inotify.read_events() {
            Ok(events) => events,
            Err(nix::errno::Errno::EAGAIN) => return Watched::Other,
            Err(_) => return Watched::Lost,
        };
        let gone = AddWatchFlags::IN_IGNORED
            | AddWatchFlags::IN_DELETE_SELF
            | AddWatchFlags::IN_MOVE_SELF
            | AddWatchFlags::IN_UNMOUNT;
        if events.iter().any(|event| event.mask.intersects(gone)) {
            return Watched::Lost;
        }
        if events
            .iter()
            .any(|event| event.name.as_deref() == Some(self.name.as_os_str()))
        {
            Watched::Appeared
        } else {
            Watched::Other
        }
    }
}

/// Why the relay stopped forwarding one subscription.
enum Forwarded {
    /// The daemon closed its end: the relay is over.
    DaemonGone,
    /// Flow closed the subscription or answered otherwise: Flow went.
    FlowClosed,
}
/// Why the relay stopped waiting for Flow.
enum Waited {
    Subscribed(UnixStream),
    DaemonGone,
    WatchLost,
}

/// The daemon's `TurnEnds`, held open for as long as the daemon holds
/// it, across every time Flow goes and comes back.
pub struct TurnEndRelay<S: SubscribesToFlow> {
    watch: FlowWatch,
    subscriber: S,
    daemon: UnixStream,
}
const DAEMON: u64 = 0;
const OTHER: u64 = 1;
/// One output to the daemon, as the emission socket answers its `TurnEnds`.
fn send(daemon: &mut UnixStream, output: EmissionOutput) -> Result<(), String> {
    output
        .signalize()
        .map_err(|error| format!("{error:?}"))
        .and_then(|signal| {
            daemon
                .write_frame(signal.bytes())
                .map_err(|error| error.to_string())
        })
}
impl<S: SubscribesToFlow> TurnEndRelay<S> {
    /// Arms the watch on Flow's socket, then relays (`run`); the daemon's
    /// connection closes when no watch can be armed.
    pub fn start(socket: PathBuf, subscriber: S, daemon: UnixStream) {
        match FlowWatch::arm(socket.clone()) {
            Ok(watch) => Self {
                watch,
                subscriber,
                daemon,
            }
            .run(),
            Err(error) => {
                JOURNAL.write(format_args!(
                    "no watch on {}: {error}; Flow's turn ends are not held",
                    socket.display()
                ));
            }
        }
    }
    /// A failed subscription, told: a contract mismatch to the daemon as
    /// `TurnEndsRefused`, loudly to the journal, every failure to the journal.
    fn failed(&mut self, failure: &SubscriptionFailure) {
        JOURNAL.write(format_args!(
            "Flow's socket at {} did not take the subscription ({failure}); \
             waiting for its next event",
            self.watch.socket().display()
        ));
        if let Some(flow_contract) = failure.flow_contract() {
            let own_contract = signal_flow::Input::contract_digest();
            JOURNAL.write(format_args!(
                "CONTRACT MISMATCH: Flow speaks contract {} and this translator \
                 {}; no turn end reaches Energy and its readings go stale until both speak one",
                flow_contract.0, own_contract.0
            ));
            let since = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs() as i64)
                .unwrap_or_default();
            let _ = send(
                &mut self.daemon,
                EmissionOutput::TurnEndsRefused(ContractMismatch {
                    since: Since(Instant(since)),
                    own_contract: OwnContract(own_contract),
                    flow_contract: FlowContract(flow_contract),
                }),
            );
        }
    }
    /// Looks for Flow once, the watch already armed; then forwards each
    /// subscription and waits for Flow's socket between them. Returns when
    /// the daemon goes, or when the place's directory is lost.
    fn run(mut self) {
        let mut subscribed = match self.subscriber.subscribe(self.watch.socket()) {
            Ok(flow) => Some(flow),
            Err(failure) => {
                self.failed(&failure);
                None
            }
        };
        loop {
            let flow = match subscribed.take() {
                Some(flow) => flow,
                None => match self.wait() {
                    Waited::Subscribed(flow) => flow,
                    Waited::DaemonGone => return,
                    Waited::WatchLost => {
                        JOURNAL.write(format_args!(
                            "the watch on {} is lost; Flow's turn ends end",
                            self.watch.socket().display()
                        ));
                        return;
                    }
                },
            };
            JOURNAL.write(format_args!(
                "subscribed to Flow's turn ends at {}",
                self.watch.socket().display()
            ));
            match self.forward(flow) {
                Forwarded::DaemonGone => return,
                Forwarded::FlowClosed => JOURNAL.write(format_args!(
                    "Flow's turn ends closed; waiting for its socket at {}",
                    self.watch.socket().display()
                )),
            }
        }
    }
    /// One epoll over the daemon's connection and one other descriptor;
    /// the daemon sends nothing after its query, so its end readable is the
    /// daemon gone.
    fn epoll(&self, other: &impl std::os::fd::AsFd) -> std::io::Result<Epoll> {
        let epoll = Epoll::new(EpollCreateFlags::EPOLL_CLOEXEC)?;
        epoll.add(
            &self.daemon,
            EpollEvent::new(EpollFlags::EPOLLIN | EpollFlags::EPOLLRDHUP, DAEMON),
        )?;
        epoll.add(other, EpollEvent::new(EpollFlags::EPOLLIN, OTHER))?;
        Ok(epoll)
    }
    /// Blocks on the next event and says which side it came from.
    fn next(epoll: &Epoll) -> Option<Vec<u64>> {
        let mut events = [EpollEvent::empty(); 2];
        loop {
            match epoll.wait(&mut events, EpollTimeout::NONE) {
                Ok(count) => return Some(events[..count].iter().map(EpollEvent::data).collect()),
                Err(nix::errno::Errno::EINTR) => continue,
                Err(_) => return None,
            }
        }
    }
    /// Waits for Flow's socket to be moved to its name and subscribes on
    /// that event. A subscription refused after the event (something moved
    /// to the name that does not listen) waits for the next one.
    fn wait(&mut self) -> Waited {
        let Ok(epoll) = self.epoll(&self.watch.inotify) else {
            return Waited::WatchLost;
        };
        loop {
            let Some(ready) = Self::next(&epoll) else {
                return Waited::WatchLost;
            };
            if ready.contains(&DAEMON) {
                return Waited::DaemonGone;
            }
            match self.watch.take() {
                Watched::Lost => return Waited::WatchLost,
                Watched::Other => {}
                Watched::Appeared => match self.subscriber.subscribe(self.watch.socket()) {
                    Ok(flow) => return Waited::Subscribed(flow),
                    Err(failure) => self.failed(&failure),
                },
            }
        }
    }
    /// Hands each frame of one subscription to the daemon, until Flow closes
    /// it, which the daemon is told as `Down`, or the daemon goes; the Flow
    /// connection is closed with it.
    fn forward(&mut self, mut flow: UnixStream) -> Forwarded {
        let Ok(epoll) = self.epoll(&flow) else {
            return Forwarded::FlowClosed;
        };
        loop {
            let Some(ready) = Self::next(&epoll) else {
                return Forwarded::FlowClosed;
            };
            if ready.contains(&DAEMON) {
                return Forwarded::DaemonGone;
            }
            let outcome = match flow.read_flow_frame() {
                Ok(frame) => turn_end_outcome(&frame),
                Err(_) => EmissionOutput::Down,
            };
            let closed = matches!(outcome, EmissionOutput::Down);
            if send(&mut self.daemon, outcome).is_err() {
                return Forwarded::DaemonGone;
            }
            if closed {
                return Forwarded::FlowClosed;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! The relay against a Flow played by the test in a scratch runtime
    //! directory. Every wait is on an event (a subscription attempt, an
    //! accepted connection, a frame) and bounded by EVENT_WAIT.
    use super::*;
    use crate::FlowFraming;
    use energy_nexus_wire::PlacesSocket;
    use signal::{Restorable, Signal};
    use std::io::ErrorKind;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;
    use std::time::Duration;

    const EVENT_WAIT: Duration = Duration::from_secs(60);
    /// How long the relay waits for a Flow that answers.
    const GREETING: Duration = Duration::from_secs(30);

    /// How one attempt failed, as the tests compare it.
    #[derive(Debug, PartialEq, Eq)]
    enum Failed {
        Transport(ErrorKind),
        GreetingRefused(signal_flow::ContractDigest),
        Other,
    }

    /// The real subscription, each attempt and its result reported to the
    /// test as it is made.
    struct Counted(mpsc::Sender<Result<(), Failed>>);
    impl SubscribesToFlow for Counted {
        fn subscribe(&self, socket: &Path) -> Result<UnixStream, SubscriptionFailure> {
            let result = observing(GREETING).subscribe(socket);
            let _ = self.0.send(
                result
                    .as_ref()
                    .map(|_| ())
                    .map_err(|failure| match failure {
                        SubscriptionFailure::Transport(error) => Failed::Transport(error.kind()),
                        SubscriptionFailure::GreetingRefused(digest) => {
                            Failed::GreetingRefused(*digest)
                        }
                        _ => Failed::Other,
                    }),
            );
            result
        }
    }

    /// A socket bound at `socket` and not listening.
    fn bound(socket: &Path) -> std::os::fd::OwnedFd {
        use nix::sys::socket::{bind, socket as open, AddressFamily, SockFlag, SockType, UnixAddr};
        use std::os::fd::AsRawFd;
        let fd = open(
            AddressFamily::Unix,
            SockType::Stream,
            SockFlag::SOCK_CLOEXEC,
            None,
        )
        .unwrap();
        bind(fd.as_raw_fd(), &UnixAddr::new(socket).unwrap()).unwrap();
        fd
    }

    /// Flow's socket placed as every Nexus at a place places its own: made
    /// under a temporary name, its mode set, listening, then renamed to its
    /// name.
    fn placed(socket: &Path) -> UnixListener {
        socket.place_socket().unwrap()
    }

    /// The other files of a shared place changing: no event of Flow's.
    /// Another Nexus places its socket and removes it; a temporary name of
    /// Flow's own is made, its mode set, and removed, as a crash between
    /// bind and rename leaves one; another file is written beside them.
    fn others_change(runtime: &Path) {
        let other = runtime.join("energy.sock");
        drop(placed(&other));
        std::fs::remove_file(&other).unwrap();
        let leftover = runtime.join(".flow.sock.1");
        drop(bound(&leftover));
        std::fs::set_permissions(&leftover, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_file(&leftover).unwrap();
        std::fs::write(runtime.join("flow.sock.part"), "not Flow's").unwrap();
        std::fs::remove_file(runtime.join("flow.sock.part")).unwrap();
    }

    /// Flow, as signal-flow 63 plays it, reads the peer's greeting and
    /// answers `receipt` to it.
    fn greeted(
        peer: &mut UnixStream,
        receipt: impl FnOnce(&signal_flow::Handshake) -> signal_flow::HandshakeReceipt,
    ) -> signal_flow::Handshake {
        let greeting = rkyv::from_bytes::<signal_flow::Handshake, rkyv::rancor::Error>(
            &peer.read_flow_frame().unwrap(),
        )
        .unwrap();
        let receipt = rkyv::to_bytes::<rkyv::rancor::Error>(&receipt(&greeting)).unwrap();
        peer.write_flow_frame(&receipt).unwrap();
        greeting
    }

    /// Flow takes one subscription: the accepted connection greets, is
    /// answered `Greeted`, and then sends its query. Flow is listening from
    /// here on, so the greeting is answered while the relay's attempt waits
    /// for it; `accepted` waits for the connection and its query.
    fn accepting(listener: &UnixListener) -> mpsc::Receiver<(UnixStream, signal_flow::Input)> {
        let (taken, take) = mpsc::channel();
        let listener = listener.try_clone().unwrap();
        std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let greeting = greeted(&mut peer, signal_flow::Input::receipt);
            assert_eq!(greeting, signal_flow::Input::greeting());
            let query = rkyv::from_bytes::<signal_flow::Input, rkyv::rancor::Error>(
                &peer.read_flow_frame().unwrap(),
            )
            .unwrap();
            let _ = taken.send((peer, query));
        });
        take
    }
    fn accepted(
        taking: mpsc::Receiver<(UnixStream, signal_flow::Input)>,
    ) -> (UnixStream, signal_flow::Input) {
        taking
            .recv_timeout(EVENT_WAIT)
            .expect("Flow takes a subscription")
    }

    /// A Flow that answers the greeting with `receipt` whatever it is, and
    /// reports what else the peer sent before it closed.
    fn answering(
        listener: &UnixListener,
        receipt: signal_flow::HandshakeReceipt,
    ) -> mpsc::Receiver<Vec<u8>> {
        let (rest, read) = mpsc::channel();
        let listener = listener.try_clone().unwrap();
        std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            greeted(&mut peer, |_| receipt);
            let mut after = Vec::new();
            let _ = std::io::Read::read_to_end(&mut peer, &mut after);
            let _ = rest.send(after);
        });
        read
    }

    fn observing(wait: Duration) -> ObserveTurnEnds {
        ObserveTurnEnds { wait }
    }

    /// The receipt of a Flow built on another contract, naming its digest.
    fn refusal() -> signal_flow::HandshakeReceipt {
        signal_flow::HandshakeReceipt::ContractMismatch(signal_flow::ContractDigest(0x60))
    }

    /// A Flow that reads the greeting, waits `delay` and then answers
    /// `Greeted` with its own digest, or never answers when `delay` is
    /// `None`; it reports when it read the greeting and what else the peer
    /// sent before it closed or Flow gave up waiting.
    fn slow(listener: &UnixListener, delay: Option<Duration>) -> mpsc::Receiver<Vec<u8>> {
        let (rest, read) = mpsc::channel();
        let listener = listener.try_clone().unwrap();
        std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let greeting = rkyv::from_bytes::<signal_flow::Handshake, rkyv::rancor::Error>(
                &peer.read_flow_frame().unwrap(),
            )
            .unwrap();
            if let Some(delay) = delay {
                std::thread::sleep(delay);
                let receipt =
                    rkyv::to_bytes::<rkyv::rancor::Error>(&signal_flow::Input::receipt(&greeting))
                        .unwrap();
                let _ = peer.write_flow_frame(&receipt);
            }
            let mut after = Vec::new();
            let _ = std::io::Read::read_to_end(&mut peer, &mut after);
            let _ = rest.send(after);
        });
        read
    }

    fn opening(at: i64) -> Vec<u8> {
        let end = signal_flow::TurnEnd {
            address: signal_flow::Address {
                aspect: signal_flow::Aspect::Mind,
                topic: signal_flow::Topic("core".into()),
                model: signal_flow::Model::Sol,
            },
            harness_kind: signal_flow::HarnessKind::Claude,
            flow_id: signal_flow::FlowId("ff3882".into()),
            observed_at: signal_flow::ObservedAt(at),
        };
        rkyv::to_bytes::<rkyv::rancor::Error>(&signal_flow::Output::TurnEndsObserved(vec![end]))
            .unwrap()
            .to_vec()
    }

    fn outcome(daemon: &mut UnixStream) -> EmissionOutput {
        Signal::<EmissionOutput>::from(daemon.read_frame().unwrap())
            .restore()
            .unwrap()
    }

    #[test]
    fn flow_absent_is_waited_for_and_each_appearance_subscribes_once() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = directory.path().to_owned();
        let socket = runtime.join("flow.sock");
        let (daemon_end, relay_end) = UnixStream::pair().unwrap();
        let mut daemon = daemon_end;
        daemon.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        let (attempted, attempts) = mpsc::channel();
        let relay = {
            let socket = socket.clone();
            std::thread::spawn(move || TurnEndRelay::start(socket, Counted(attempted), relay_end))
        };
        let attempt = || attempts.recv_timeout(EVENT_WAIT).expect("an attempt");

        // Flow absent: looked for once, after the watch is armed.
        assert_eq!(attempt(), Err(Failed::Transport(ErrorKind::NotFound)));
        // Other files of the place change: no attempt. (Shown by the next
        // attempt, which follows them in the watch's order: it finds the
        // socket bound, so it was made on that event, not on these.)
        others_change(&runtime);
        // A socket that does not listen moved to Flow's name: one attempt,
        // refused, and the relay waits for the next event, not on a timer.
        let moved = runtime.join("unlistened");
        let unlistened = bound(&moved);
        std::fs::rename(&moved, &socket).unwrap();
        assert_eq!(
            attempt(),
            Err(Failed::Transport(ErrorKind::ConnectionRefused))
        );
        // Flow places its socket over the stale one: made under its
        // temporary name, its mode set, listening (no event of the name's),
        // then moved to its name: that event subscribes, at once.
        let first = placed(&socket);
        let taking = accepting(&first);
        drop(unlistened);
        assert_eq!(attempt(), Ok(()));
        let (mut peer, query) = accepted(taking);
        assert_eq!(
            query,
            signal_flow::Input::Observe(signal_flow::ObserveSelection::TurnEnds)
        );
        peer.write_flow_frame(&opening(100)).unwrap();
        assert!(
            matches!(outcome(&mut daemon), EmissionOutput::TurnEndsObserved(ends) if ends[0].at.0.0 == 100)
        );

        // Flow goes: it closes the subscription and removes its socket. The
        // daemon is told, and nothing is attempted.
        drop(peer);
        assert_eq!(outcome(&mut daemon), EmissionOutput::Down);
        drop(first);
        std::fs::remove_file(&socket).unwrap();
        others_change(&runtime);

        // Flow comes back and places its socket. One subscription; its
        // opening reaches the daemon.
        let second = placed(&socket);
        let taking = accepting(&second);
        assert_eq!(attempt(), Ok(()));
        let (mut peer, query) = accepted(taking);
        assert_eq!(
            query,
            signal_flow::Input::Observe(signal_flow::ObserveSelection::TurnEnds)
        );
        peer.write_flow_frame(&opening(200)).unwrap();
        assert!(
            matches!(outcome(&mut daemon), EmissionOutput::TurnEndsObserved(ends) if ends[0].at.0.0 == 200)
        );
        // A turn end on the new subscription is relayed as before.
        let ended = signal_flow::Output::TurnEnded(signal_flow::TurnEnd {
            address: signal_flow::Address {
                aspect: signal_flow::Aspect::Mind,
                topic: signal_flow::Topic("energyNexus".into()),
                model: signal_flow::Model::Sol,
            },
            harness_kind: signal_flow::HarnessKind::Codex,
            flow_id: signal_flow::FlowId("ff3882".into()),
            observed_at: signal_flow::ObservedAt(201),
        });
        peer.write_flow_frame(&rkyv::to_bytes::<rkyv::rancor::Error>(&ended).unwrap())
            .unwrap();
        assert!(
            matches!(outcome(&mut daemon), EmissionOutput::TurnEnded(end) if end.at.0.0 == 201)
        );

        // The daemon goes: the relay closes Flow's connection and ends.
        drop(daemon);
        peer.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        let mut rest = Vec::new();
        assert_eq!(std::io::Read::read_to_end(&mut peer, &mut rest).unwrap(), 0);
        relay.join().unwrap();
        // Four attempts in all: the first look, the refused one, and one on
        // each placing of Flow's socket; no other.
        assert!(attempts.try_recv().is_err(), "no further attempt");
        second.set_nonblocking(true).unwrap();
        assert_eq!(
            second.accept().map(|_| ()).map_err(|error| error.kind()),
            Err(ErrorKind::WouldBlock),
            "one subscription on Flow's return"
        );
    }

    #[test]
    fn flow_already_listening_is_subscribed_at_once_and_a_lost_place_ends_the_relay() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = directory.path().join("runtime");
        std::fs::create_dir(&runtime).unwrap();
        let socket = runtime.join("flow.sock");
        let listener = placed(&socket);
        let taking = accepting(&listener);
        let (mut daemon, relay_end) = UnixStream::pair().unwrap();
        daemon.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        let (attempted, attempts) = mpsc::channel();
        let relay = std::thread::spawn({
            let socket = socket.clone();
            move || TurnEndRelay::start(socket, Counted(attempted), relay_end)
        });
        assert_eq!(attempts.recv_timeout(EVENT_WAIT).unwrap(), Ok(()));
        let (peer, _) = accepted(taking);
        // Flow goes, and the daemon is told. Then the place's runtime
        // directory is removed: the watch is lost, and the relay ends.
        drop(peer);
        assert_eq!(outcome(&mut daemon), EmissionOutput::Down);
        drop(listener);
        std::fs::remove_dir_all(&runtime).unwrap();
        assert!(daemon.read_frame().is_err(), "the relay closed");
        relay.join().unwrap();
        assert!(attempts.try_recv().is_err(), "no attempt after the first");
    }

    #[test]
    fn a_refused_greeting_is_a_typed_failure_and_no_query_is_sent() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("flow.sock");
        let listener = placed(&socket);
        let rest = answering(&listener, refusal());
        match observing(GREETING).subscribe(&socket) {
            Err(SubscriptionFailure::GreetingRefused(digest)) => {
                assert_eq!(digest, signal_flow::ContractDigest(0x60))
            }
            other => panic!("a typed refusal, got {other:?}"),
        }
        assert!(
            rest.recv_timeout(EVENT_WAIT)
                .expect("Flow's connection ends")
                .is_empty(),
            "nothing follows a refused greeting"
        );
    }

    #[test]
    fn a_greeting_answered_with_another_contract_is_a_typed_failure() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("flow.sock");
        let listener = placed(&socket);
        let other = signal_flow::ContractDigest(0x61);
        let rest = answering(&listener, signal_flow::HandshakeReceipt::Greeted(other));
        match observing(GREETING).subscribe(&socket) {
            Err(SubscriptionFailure::GreetedAnotherContract(digest)) => assert_eq!(digest, other),
            other => panic!("a typed failure, got {other:?}"),
        }
        assert!(rest.recv_timeout(EVENT_WAIT).unwrap().is_empty());
    }

    #[test]
    fn a_flow_that_never_answers_the_greeting_is_a_typed_timeout_and_no_query_is_sent() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("flow.sock");
        let listener = placed(&socket);
        let rest = slow(&listener, None);
        let wait = Duration::from_millis(150);
        let begun = std::time::Instant::now();
        match observing(wait).subscribe(&socket) {
            Err(SubscriptionFailure::GreetingUnanswered(waited)) => assert_eq!(waited, wait),
            other => panic!("a typed timeout, got {other:?}"),
        }
        assert!(
            begun.elapsed() < Duration::from_secs(10),
            "the configured wait ended it, not the default's thirty seconds"
        );
        // The failed subscription's connection is closed with nothing after
        // the greeting: no Input was sent.
        assert!(
            rest.recv_timeout(EVENT_WAIT)
                .expect("the connection ends")
                .is_empty(),
            "nothing follows an unanswered greeting"
        );
    }

    #[test]
    fn the_configured_greeting_wait_is_the_one_honoured() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("flow.sock");
        let listener = placed(&socket);
        let delay = Duration::from_millis(1500);
        // A wait shorter than Flow's answer fails, typed, with that wait.
        let rest = slow(&listener, Some(delay));
        let short = Duration::from_millis(200);
        assert!(matches!(
            observing(short).subscribe(&socket),
            Err(SubscriptionFailure::GreetingUnanswered(waited)) if waited == short
        ));
        assert!(rest.recv_timeout(EVENT_WAIT).unwrap().is_empty());
        // A wait longer than the same answer opens the subscription, and the
        // Input follows the greeting.
        let (taken, take) = mpsc::channel();
        let listening = listener.try_clone().unwrap();
        std::thread::spawn(move || {
            let (mut peer, _) = listening.accept().unwrap();
            let greeting = rkyv::from_bytes::<signal_flow::Handshake, rkyv::rancor::Error>(
                &peer.read_flow_frame().unwrap(),
            )
            .unwrap();
            std::thread::sleep(delay);
            let receipt =
                rkyv::to_bytes::<rkyv::rancor::Error>(&signal_flow::Input::receipt(&greeting))
                    .unwrap();
            peer.write_flow_frame(&receipt).unwrap();
            let query = rkyv::from_bytes::<signal_flow::Input, rkyv::rancor::Error>(
                &peer.read_flow_frame().unwrap(),
            )
            .unwrap();
            let _ = taken.send((peer, query));
        });
        let long = Duration::from_secs(20);
        let _flow = observing(long).subscribe(&socket).expect("a subscription");
        let (_peer, query) = accepted(take);
        assert_eq!(
            query,
            signal_flow::Input::Observe(signal_flow::ObserveSelection::TurnEnds)
        );
    }

    #[test]
    fn a_flow_that_refuses_the_greeting_is_waited_on_until_its_socket_is_placed_again() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = directory.path().join("runtime");
        std::fs::create_dir(&runtime).unwrap();
        let socket = runtime.join("flow.sock");
        let refusing = placed(&socket);
        let rest = answering(&refusing, refusal());
        let (mut daemon, relay_end) = UnixStream::pair().unwrap();
        daemon.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        let (attempted, attempts) = mpsc::channel();
        let relay = std::thread::spawn({
            let socket = socket.clone();
            move || TurnEndRelay::start(socket, Counted(attempted), relay_end)
        });
        let attempt = || attempts.recv_timeout(EVENT_WAIT).expect("an attempt");
        // The first look is refused at the greeting, and no query follows.
        assert_eq!(
            attempt(),
            Err(Failed::GreetingRefused(signal_flow::ContractDigest(0x60)))
        );
        assert!(rest.recv_timeout(EVENT_WAIT).unwrap().is_empty());
        // The daemon is told, typed: Flow's digest and this translator's.
        assert!(matches!(
            outcome(&mut daemon),
            EmissionOutput::TurnEndsRefused(mismatch)
                if mismatch.flow_contract.0 == signal_flow::ContractDigest(0x60)
                    && mismatch.own_contract.0 == signal_flow::Input::contract_digest()
        ));
        // The relay waits on the socket's next event, not on a timer. A
        // Flow that greets properly is placed; the next attempt succeeds.
        std::fs::remove_file(&socket).unwrap();
        drop(refusing);
        let second = placed(&socket);
        let taking = accepting(&second);
        assert_eq!(attempt(), Ok(()));
        let (mut peer, query) = accepted(taking);
        assert_eq!(
            query,
            signal_flow::Input::Observe(signal_flow::ObserveSelection::TurnEnds)
        );
        peer.write_flow_frame(&opening(300)).unwrap();
        assert!(
            matches!(outcome(&mut daemon), EmissionOutput::TurnEndsObserved(ends) if ends[0].at.0.0 == 300)
        );
        drop(daemon);
        peer.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        let mut closed = Vec::new();
        assert_eq!(
            std::io::Read::read_to_end(&mut peer, &mut closed).unwrap(),
            0
        );
        relay.join().unwrap();
        assert!(attempts.try_recv().is_err(), "no further attempt");
    }
}
