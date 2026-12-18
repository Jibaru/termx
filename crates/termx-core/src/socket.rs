//! The local socket of termx, which the hooks of Claude Code, the `termx`
//! command and its MCP server talk to.
//!
//! The protocol is that of [`termx_protocol`]: one JSON request per line,
//! one response line for each, except for a stream (`eventsSubscribe`),
//! whose handler writes lines through the [`EventSink`] of its request
//! until it answers. This module only listens, authenticates and frames:
//! what a request does is up to the [`Handler`] given to [`Server::start`].
//!
//! # Who can connect
//!
//! Only processes of the user who runs termx, on the same machine, and
//! only with the ticket of this run ([`Server::ticket`]), which termx gives
//! to the programs of its terminals and to nothing else:
//!
//! - **macOS and Linux**: a Unix domain socket, `<pid>.sock`, with mode
//!   `0600`, in a directory of the user with mode `0700`
//!   ([`socket_dir`]). The user id of every peer is checked as well.
//!   Nothing listens on the network.
//! - **Windows**: a named pipe, `\\.\pipe\termx-<pid>-<random>`, whose
//!   access list grants access to the current user only, which refuses
//!   remote clients, and which termx must have created itself (the first
//!   instance of the name: a pipe some other program created first is not
//!   used).
//!
//! # Limits
//!
//! A line is at most [`MAX_MESSAGE_BYTES`] bytes; a longer one is answered
//! with `tooLarge` and the connection is closed. At most
//! [`MAX_CONNECTIONS`] connections are served at once; more wait for a
//! place in the backlog of the socket, which the system bounds (128 on
//! macOS and Linux; a pipe has as many instances as places, plus one), and
//! the hooks give up on their own after a short time. A connection that
//! takes longer than [`IDLE_TIMEOUT`] to send a line is closed: a hook
//! sends its one line at once, so a process that opens connections and
//! sends nothing holds a place for no longer than that, and there are more
//! places than a burst of hooks needs. Input that is not a request is
//! answered with an error and never stops the server. A request without
//! the right ticket is logged once, then counted (at 10, 100, 1000...).
//!
//! # Life of the socket
//!
//! The socket exists while the [`Server`] does. [`Server::shutdown`] (or
//! dropping it) removes the socket file. A socket file left by a termx that
//! crashed is removed by the next termx that starts: the file is named
//! after the process that created it, and files of processes that are gone
//! are deleted.
//!
//! Nothing here logs what a request contains: only counts and kinds.

use std::io;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use termx_protocol::{
    ErrorKind, MAX_MESSAGE_BYTES, Op, Response, SUPPORTED_VERSIONS, TICKET_HEX_LEN,
    is_valid_session_id, tickets_match,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{Semaphore, watch};

use crate::diagnostics::tracing::{debug, info, warn};
use crate::pty::lock;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::socket_dir;
#[cfg(windows)]
pub(crate) use windows::current_user_sid;

/// The most connections served at once.
pub const MAX_CONNECTIONS: usize = 128;

/// How long a connection may take to send a line before it is closed.
pub const IDLE_TIMEOUT: Duration = Duration::from_millis(500);

/// What the server does with the requests it accepted: those that carry
/// the ticket and an operation of their version.
pub trait Handler: Send + Sync + 'static {
    /// Carries out `op` and says how it went.
    fn handle(&self, op: Op) -> Response;

    /// Carries out `request`. By default, [`handle`](Self::handle) of its
    /// operation; a handler that needs to know who asks overrides it.
    fn handle_request(&self, request: Incoming) -> Response {
        self.handle(request.op)
    }
}

/// A request the server accepted.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Incoming {
    /// What is asked.
    pub op: Op,
    /// The version of the protocol of the request.
    pub version: u32,
    /// The session the client says it runs in. Only as trustworthy as the
    /// ticket: any program with the ticket can name any session. See
    /// [`peer`](Self::peer) for how to check it.
    pub caller: Option<String>,
    /// The process of the client, as the system tells it (the credentials
    /// of a Unix socket, the client of a named pipe): what it says cannot
    /// change it. `None` when the system does not tell.
    pub peer: Option<u32>,
    /// Set when the client goes away before it is answered: an operation
    /// that waits stops then.
    pub hangup: Hangup,
    /// Where an operation that streams (`eventsSubscribe`) writes the lines
    /// that come before its response.
    pub stream: EventSink,
}

/// How many lines of a stream may wait to be written before the client is
/// taken for one that does not read.
pub const STREAM_BUFFER: usize = 256;

/// Where a handler writes the lines of a stream, before its response: each
/// goes to the client as soon as it can be written. A sink that leads
/// nowhere (no connection streams there) takes nothing.
#[derive(Debug, Clone, Default)]
pub struct EventSink(Option<tokio::sync::mpsc::Sender<Response>>);

/// What became of a line given to an [`EventSink`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emitted {
    /// It is on its way.
    Sent,
    /// Too many lines wait already: the client does not read.
    Full,
    /// Nobody reads any more, or nobody ever did.
    Closed,
}

/// Every sink is the same to a request that is compared: what it carries
/// is not.
impl PartialEq for EventSink {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl EventSink {
    /// A sink and what reads it, `capacity` lines deep: for the connection,
    /// and for tests of handlers, which read with
    /// [`try_recv`](tokio::sync::mpsc::Receiver::try_recv).
    #[must_use]
    pub fn channel(capacity: usize) -> (Self, tokio::sync::mpsc::Receiver<Response>) {
        let (sender, receiver) = tokio::sync::mpsc::channel(capacity.max(1));
        (Self(Some(sender)), receiver)
    }

    /// Whether lines given here reach a client.
    #[must_use]
    pub fn streams(&self) -> bool {
        self.0.as_ref().is_some_and(|sender| !sender.is_closed())
    }

    /// Sends `line` on its way, without waiting.
    pub fn emit(&self, line: Response) -> Emitted {
        use tokio::sync::mpsc::error::TrySendError;
        let Some(sender) = &self.0 else {
            return Emitted::Closed;
        };
        match sender.try_send(line) {
            Ok(()) => Emitted::Sent,
            Err(TrySendError::Full(_)) => Emitted::Full,
            Err(TrySendError::Closed(_)) => Emitted::Closed,
        }
    }
}

/// Whether the client of a request went away: it closed the connection, or
/// its process ended. Shared between the connection, which sets it, and
/// the handler, which looks.
#[derive(Debug, Clone, Default)]
pub struct Hangup(Arc<std::sync::atomic::AtomicBool>);

impl Hangup {
    /// A client that has not gone away.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the client went away.
    #[must_use]
    pub fn is_set(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Records that the client went away.
    pub fn set(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

impl PartialEq for Hangup {
    fn eq(&self, other: &Self) -> bool {
        self.is_set() == other.is_set()
    }
}

impl Incoming {
    /// A request for `op` from `caller`, as a version 2 client sends it:
    /// for handlers and their tests.
    #[must_use]
    pub fn new(op: Op, caller: Option<&str>) -> Self {
        Self {
            version: op.version().max(2),
            op,
            caller: caller.map(str::to_owned),
            peer: None,
            hangup: Hangup::new(),
            stream: EventSink::default(),
        }
    }

    /// The same request, from the process `peer`: for handlers and their
    /// tests.
    #[must_use]
    pub fn from_peer(mut self, peer: Option<u32>) -> Self {
        self.peer = peer;
        self
    }

    /// The same request, streaming its lines to `stream`: for handlers and
    /// their tests.
    #[must_use]
    pub fn streaming_to(mut self, stream: EventSink) -> Self {
        self.stream = stream;
        self
    }
}

impl<F: Fn(Op) -> Response + Send + Sync + 'static> Handler for F {
    fn handle(&self, op: Op) -> Response {
        self(op)
    }
}

/// How a [`Server`] is set up. Start from [`ServerConfig::default`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ServerConfig {
    /// See [`MAX_CONNECTIONS`].
    pub max_connections: usize,
    /// See [`IDLE_TIMEOUT`].
    pub idle_timeout: Duration,
    /// The directory of the socket (macOS and Linux). [`socket_dir`] when
    /// `None`.
    pub dir: Option<std::path::PathBuf>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            max_connections: MAX_CONNECTIONS,
            idle_timeout: IDLE_TIMEOUT,
            dir: None,
        }
    }
}

/// The local socket, listening on a thread of its own.
pub struct Server {
    address: String,
    ticket: String,
    stop: watch::Sender<bool>,
    thread: std::sync::Mutex<Option<JoinHandle<()>>>,
    #[cfg(unix)]
    path: std::path::PathBuf,
}

impl Server {
    /// Creates the socket and starts serving `handler` on it.
    ///
    /// # Errors
    ///
    /// Fails when the socket cannot be created: no directory for it, a
    /// directory that is not the user's own, a pipe name already taken.
    pub fn start(handler: Arc<dyn Handler>, config: ServerConfig) -> io::Result<Self> {
        let ticket = new_ticket()?;
        let (stop, stopped) = watch::channel(false);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        let shared = Arc::new(Shared {
            handler,
            ticket: ticket.clone(),
            idle_timeout: config.idle_timeout,
            permits: Arc::new(Semaphore::new(config.max_connections.max(1))),
            refused: std::sync::atomic::AtomicU64::new(0),
        });

        #[cfg(unix)]
        let (listener, path) = {
            let _guard = runtime.enter();
            unix::bind(config.dir.as_deref())?
        };
        #[cfg(unix)]
        let address = path.to_string_lossy().into_owned();
        #[cfg(windows)]
        let (listener, address) = {
            let _guard = runtime.enter();
            windows::Listener::create(config.max_connections.max(1))?
        };

        let thread = thread::Builder::new()
            .name("termx-socket".to_owned())
            .spawn(move || {
                runtime.block_on(async move {
                    #[cfg(unix)]
                    unix::serve(listener, shared, stopped).await;
                    #[cfg(windows)]
                    listener.serve(shared, stopped).await;
                });
                // Dropping the runtime would wait for every request still
                // being carried out on its blocking pool, however long it
                // takes: closing the socket, which the application does when
                // it quits, must not.
                runtime.shutdown_timeout(SHUTDOWN_WAIT);
            })?;
        info!("socket listening");
        Ok(Self {
            address,
            ticket,
            stop,
            thread: std::sync::Mutex::new(Some(thread)),
            #[cfg(unix)]
            path,
        })
    }

    /// The address clients connect to: what [`termx_protocol::ENV_SOCKET`]
    /// holds.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The ticket of this run: what [`termx_protocol::ENV_TICKET`] holds.
    #[must_use]
    pub fn ticket(&self) -> &str {
        &self.ticket
    }

    /// Stops serving and removes the socket. Connections in progress are
    /// dropped. Called when the server is dropped.
    pub fn shutdown(&self) {
        let _ = self.stop.send(true);
        if let Some(thread) = lock(&self.thread).take() {
            let _ = thread.join();
            #[cfg(unix)]
            unix::remove(&self.path);
            info!("socket closed");
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server").finish_non_exhaustive()
    }
}

/// What every connection needs.
struct Shared {
    handler: Arc<dyn Handler>,
    ticket: String,
    idle_timeout: Duration,
    permits: Arc<Semaphore>,
    /// Requests refused for their ticket, for the log.
    refused: std::sync::atomic::AtomicU64,
}

/// A ticket drawn from the random generator of the system.
fn new_ticket() -> io::Result<String> {
    let mut bytes = [0u8; TICKET_HEX_LEN / 2];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Serves one connection until it ends, goes silent, or sends something
/// that is not worth answering further.
async fn serve_connection(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    shared: &Arc<Shared>,
    peer: Option<u32>,
) {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = tokio::time::timeout(
            shared.idle_timeout,
            read_line(&mut reader, &mut line, MAX_MESSAGE_BYTES),
        )
        .await;
        let (response, close) = match read {
            // Silent for too long.
            Err(_) => return,
            Ok(Err(_) | Ok(Line::End)) => return,
            Ok(Ok(Line::TooLong)) => (
                Response::error(
                    ErrorKind::TooLarge,
                    format!("a line is at most {MAX_MESSAGE_BYTES} bytes"),
                ),
                true,
            ),
            // On the blocking pool: an operation of version 2 can read and
            // write files, and the hooks of other connections must not
            // wait for it.
            Ok(Ok(Line::Complete)) => {
                let request = std::mem::take(&mut line);
                let shared = Arc::clone(shared);
                let hangup = Hangup::new();
                // The lines a stream writes before its response.
                let (sink, mut lines) = EventSink::channel(STREAM_BUFFER);
                let task = {
                    let hangup = hangup.clone();
                    let shared = Arc::clone(&shared);
                    tokio::task::spawn_blocking(move || {
                        answer(&request, &shared, peer, &hangup, sink)
                    })
                };
                tokio::pin!(task);
                // Meanwhile, the end of the connection means the client went
                // away; more input (a next request) means it is still there.
                let mut watching = true;
                // Whether the lines of a stream can still be written.
                let mut writing = true;
                // Whether the request streams: it wrote a line before its
                // response.
                let mut streaming = false;
                let answered = loop {
                    tokio::select! {
                        answered = &mut task => break answered,
                        more = reader.fill_buf(), if watching => {
                            match more {
                                Err(_) => {
                                    watching = false;
                                    hangup.set();
                                }
                                Ok([]) => {
                                    watching = false;
                                    hangup.set();
                                }
                                // A stream reads nothing more: what comes is
                                // dropped, and its end still seen.
                                Ok(more) if streaming => {
                                    let taken = more.len();
                                    reader.consume(taken);
                                }
                                Ok(_) => watching = false,
                            }
                        }
                        Some(line) = lines.recv(), if writing => {
                            if !streaming {
                                streaming = true;
                                watching = true;
                            }
                            if !write_line(&mut writer, &line, shared.idle_timeout).await {
                                // It does not read: the stream ends.
                                writing = false;
                                lines.close();
                                hangup.set();
                            }
                        }
                    }
                };
                // The lines written just before the response go first.
                while writing && let Ok(line) = lines.try_recv() {
                    writing = write_line(&mut writer, &line, shared.idle_timeout).await;
                }
                // A line of the stream may have been cut: nothing more.
                if !writing {
                    return;
                }
                match answered {
                    Ok(answered) => answered,
                    Err(_) => (
                        Response::error(ErrorKind::Internal, "termx could not carry it out"),
                        false,
                    ),
                }
            }
        };
        let written = write_line(&mut writer, &response, shared.idle_timeout).await;
        if close || !written {
            return;
        }
    }
}

/// Writes `response` as one line, within `timeout`; whether it was.
async fn write_line(
    writer: &mut (impl AsyncWrite + Unpin),
    response: &Response,
    timeout: Duration,
) -> bool {
    let written = tokio::time::timeout(timeout, async {
        writer.write_all(&response.to_line()).await?;
        writer.flush().await
    })
    .await;
    matches!(written, Ok(Ok(())))
}

/// What [`read_line`] read.
enum Line {
    /// A whole line, without its newline.
    Complete,
    /// The connection ended. Bytes without a newline before the end are
    /// dropped.
    End,
    /// The line is longer than allowed; what was read of it is dropped.
    TooLong,
}

/// Reads one line into `line`, at most `limit` bytes with its newline.
async fn read_line(
    reader: &mut (impl tokio::io::AsyncBufRead + Unpin),
    line: &mut Vec<u8>,
    limit: usize,
) -> io::Result<Line> {
    // Past the limit, the rest of the line is read and dropped, so that
    // the client is still reading when it gets its answer (closing on
    // unread input would reset the connection and lose the answer), up to
    // `DISCARD_LIMIT`.
    let mut discarded = 0usize;
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(if discarded > 0 {
                Line::TooLong
            } else {
                Line::End
            });
        }
        let (taken, found) = match available.iter().position(|b| *b == b'\n') {
            Some(at) => (at + 1, true),
            None => (available.len(), false),
        };
        if discarded > 0 || line.len() + taken > limit {
            discarded += taken;
            line.clear();
            reader.consume(taken);
            if found || discarded > DISCARD_LIMIT {
                return Ok(Line::TooLong);
            }
            continue;
        }
        line.extend_from_slice(&available[..taken]);
        reader.consume(taken);
        if found {
            line.pop();
            return Ok(Line::Complete);
        }
    }
}

/// How long closing the socket waits for the requests still being carried
/// out. One that takes longer is left to finish on its own.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(500);

/// How much of a line that is too long is read and dropped before the
/// connection is closed anyway.
const DISCARD_LIMIT: usize = 16 * 1024 * 1024;

/// Whether `n` is 10, 100, 1000...
fn is_power_of_ten(mut n: u64) -> bool {
    if n < 10 {
        return false;
    }
    while n.is_multiple_of(10) {
        n /= 10;
    }
    n == 1
}

/// The response to one line, and whether to close the connection after
/// it.
fn answer(
    line: &[u8],
    shared: &Shared,
    peer: Option<u32>,
    hangup: &Hangup,
    stream: EventSink,
) -> (Response, bool) {
    let refuse = |kind, message: &str| (Response::error(kind, message), true);
    let Ok(serde_json::Value::Object(mut request)) = serde_json::from_slice(line) else {
        debug!(
            bytes = line.len(),
            "socket: a request was not a JSON object"
        );
        return refuse(ErrorKind::Malformed, "a request is a JSON object");
    };
    let Some(version) = request
        .get("v")
        .and_then(serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| SUPPORTED_VERSIONS.contains(v))
    else {
        return refuse(
            ErrorKind::UnsupportedVersion,
            "this termx speaks versions 1, 2 and 3 of the protocol",
        );
    };
    let refuse = |kind, message: &str| (Response::error(kind, message).in_version(version), true);
    let ticket_matches = request
        .get("ticket")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|ticket| tickets_match(&shared.ticket, ticket));
    if !ticket_matches {
        let refused = shared
            .refused
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        if refused == 1 || is_power_of_ten(refused) {
            warn!(
                refused,
                "socket: requests without the right ticket were refused"
            );
        }
        return refuse(ErrorKind::Unauthorized, "the ticket is missing or wrong");
    }
    request.remove("v");
    request.remove("ticket");
    let caller = match request.remove("caller") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(caller)) if is_valid_session_id(&caller) => Some(caller),
        Some(_) => return refuse(ErrorKind::Malformed, "the caller is not a session"),
    };
    let known = request
        .get("op")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|op| Op::names(version).contains(&op));
    if !known {
        return (
            Response::error(
                ErrorKind::UnknownOp,
                "this termx does not know this operation in this version of the protocol",
            )
            .in_version(version),
            false,
        );
    }
    match serde_json::from_value::<Op>(serde_json::Value::Object(request)) {
        Ok(Op::Ping) => (Response::pong(crate::version()).in_version(version), false),
        Ok(op) => {
            let handler = Arc::clone(&shared.handler);
            let incoming = Incoming {
                op,
                version,
                caller,
                peer,
                hangup: hangup.clone(),
                stream,
            };
            // A panic in the handler is a bug; it must not take the
            // server down with it.
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                handler.handle_request(incoming)
            })) {
                Ok(response) => (response.in_version(version), false),
                Err(_) => (
                    Response::error(ErrorKind::Internal, "termx could not carry it out")
                        .in_version(version),
                    false,
                ),
            }
        }
        Err(_) => refuse(ErrorKind::Malformed, "the fields of the request are wrong"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(handler: impl Handler) -> Shared {
        Shared {
            handler: Arc::new(handler),
            ticket: "0123456789abcdef0123456789abcdef".to_owned(),
            idle_timeout: IDLE_TIMEOUT,
            permits: Arc::new(Semaphore::new(1)),
            refused: std::sync::atomic::AtomicU64::new(0),
        }
    }

    fn answer_to(line: &str) -> (serde_json::Value, bool) {
        let shared = shared(|_| Response::ok());
        let (response, close) = answer(
            line.as_bytes(),
            &shared,
            None,
            &Hangup::new(),
            EventSink::default(),
        );
        (serde_json::to_value(response).unwrap(), close)
    }

    const TICKET: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn requests_are_answered_according_to_what_they_are() {
        let kind = |line: &str| answer_to(line).0["error"]["kind"].clone();

        assert_eq!(kind("not json"), "malformed");
        assert_eq!(kind("[1]"), "malformed");
        assert_eq!(
            kind(r#"{"v":4,"ticket":"x","op":"ping"}"#),
            "unsupportedVersion"
        );
        assert_eq!(kind(r#"{"ticket":"x","op":"ping"}"#), "unsupportedVersion");
        // An operation of version 2 in a request of version 1.
        assert_eq!(
            kind(&format!(
                r#"{{"v":1,"ticket":"{TICKET}","op":"sessionList"}}"#
            )),
            "unknownOp"
        );
        assert_eq!(
            kind(&format!(
                r#"{{"v":2,"ticket":"{TICKET}","caller":"../x","op":"sessionList"}}"#
            )),
            "malformed"
        );
        // An operation of version 3 in a request of version 2: a client of
        // version 2 never sends one, and gets what it always got.
        for op in [
            "whoami",
            "eventsSubscribe",
            "sessionInspect",
            "skillSetup",
            "skillStatus",
        ] {
            assert_eq!(
                kind(&format!(r#"{{"v":2,"ticket":"{TICKET}","op":"{op}"}}"#)),
                "unknownOp",
                "{op}"
            );
        }
        assert_eq!(kind(r#"{"v":1,"op":"ping"}"#), "unauthorized");
        assert_eq!(
            kind(r#"{"v":1,"ticket":"0123456789abcdef0123456789abcdee","op":"ping"}"#),
            "unauthorized"
        );
        assert_eq!(
            kind(&format!(r#"{{"v":1,"ticket":"{TICKET}","op":"fly"}}"#)),
            "unknownOp"
        );
        assert_eq!(
            kind(&format!(r#"{{"v":1,"ticket":"{TICKET}","op":"hook"}}"#)),
            "malformed"
        );

        let (pong, close) = answer_to(&format!(r#"{{"v":1,"ticket":"{TICKET}","op":"ping"}}"#));
        assert!(!close);
        assert_eq!(pong["ok"], true);
        assert_eq!(pong["v"], 1);
        assert_eq!(pong["protocol"], 3);
        assert_eq!(pong["protocols"], serde_json::json!([1, 2, 3]));

        let (ok, close) = answer_to(&format!(
            r#"{{"v":1,"ticket":"{TICKET}","op":"hook","session":"s-1","event":{{"name":"Stop","at":1}}}}"#
        ));
        assert!(!close);
        assert_eq!(ok, serde_json::json!({"v": 1, "ok": true}));
    }

    #[test]
    fn version_2_requests_reach_the_handler_with_their_caller() {
        let seen = Arc::new(std::sync::Mutex::new(None));
        struct Recorder(Arc<std::sync::Mutex<Option<Incoming>>>);
        impl Handler for Recorder {
            fn handle(&self, _: Op) -> Response {
                unreachable!()
            }
            fn handle_request(&self, request: Incoming) -> Response {
                *self.0.lock().unwrap() = Some(request);
                Response::with_result(&serde_json::json!({"sessions": []}))
            }
        }
        let shared = shared(Recorder(Arc::clone(&seen)));
        let line = format!(r#"{{"v":2,"ticket":"{TICKET}","caller":"s-1","op":"sessionList"}}"#);

        let (response, close) = answer(
            line.as_bytes(),
            &shared,
            Some(7),
            &Hangup::new(),
            EventSink::default(),
        );

        assert!(!close);
        assert_eq!(response.v, 2);
        assert_eq!(response.result, Some(serde_json::json!({"sessions": []})));
        let seen = seen.lock().unwrap().clone().unwrap();
        assert_eq!(seen.op, Op::SessionList);
        assert_eq!(seen.caller.as_deref(), Some("s-1"));
        assert_eq!(seen.peer, Some(7));
        assert_eq!(seen.version, 2);
    }

    #[test]
    fn a_version_1_hook_is_answered_in_version_1() {
        let shared = shared(|_| Response::with_result(&1));
        let line = format!(
            r#"{{"v":1,"ticket":"{TICKET}","op":"hook","session":"s-1","event":{{"name":"Stop","at":1}}}}"#
        );
        let (response, _) = answer(
            line.as_bytes(),
            &shared,
            Some(7),
            &Hangup::new(),
            EventSink::default(),
        );
        assert_eq!(response.v, 1);
    }

    #[test]
    fn only_refusals_that_say_nothing_more_can_be_done_close_the_connection() {
        assert!(answer_to("x").1);
        assert!(answer_to(r#"{"v":1,"op":"ping"}"#).1);
        assert!(!answer_to(&format!(r#"{{"v":1,"ticket":"{TICKET}","op":"fly"}}"#)).1);
    }

    #[test]
    fn a_handler_that_panics_is_an_internal_error() {
        let shared = shared(|_| -> Response { panic!("bug") });
        let line = format!(
            r#"{{"v":1,"ticket":"{TICKET}","op":"hook","session":"s-1","event":{{"name":"Stop","at":1}}}}"#
        );
        let (response, close) = answer(
            line.as_bytes(),
            &shared,
            Some(7),
            &Hangup::new(),
            EventSink::default(),
        );
        assert_eq!(response.error.unwrap().kind, ErrorKind::Internal);
        assert!(!close);
    }

    #[test]
    fn refusals_are_logged_once_then_counted() {
        let logged: Vec<u64> = (1..=2000)
            .filter(|n| *n == 1 || is_power_of_ten(*n))
            .collect();
        assert_eq!(logged, [1, 10, 100, 1000]);
    }

    #[test]
    fn tickets_are_random_and_well_formed() {
        let a = new_ticket().unwrap();
        let b = new_ticket().unwrap();
        assert_ne!(a, b);
        assert!(termx_protocol::is_valid_ticket(&a), "{a}");
    }
}
