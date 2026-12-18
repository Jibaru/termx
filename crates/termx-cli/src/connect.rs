//! Talking to the termx a program runs in, for the `termx` command and its
//! MCP server: version 2 of the protocol, over the socket named by the
//! variables termx gives the programs of its terminals.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use termx_protocol::hook::Target;
use termx_protocol::{ErrorKind, Op, Request, Response, WireError, client};

/// How long termx may take to answer. Changing the configuration writes a
/// file; nothing takes longer than that, but the operations that wait
/// ([`deadline`]).
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// How long termx may take to answer `op`: [`TIMEOUT`], and for the
/// operations that wait, as long as they may wait and [`TIMEOUT`] more.
#[must_use]
pub fn deadline(op: &Op) -> Duration {
    use termx_protocol::control::{
        DEFAULT_WAIT_SECONDS, MAX_SEND_KEYS, MAX_WAIT_SECONDS, SEND_CONFIRM_SECONDS,
        SKILL_CONFIRM_SECONDS,
    };
    match op {
        Op::SessionWait {
            timeout_seconds, ..
        } => {
            let seconds = timeout_seconds
                .unwrap_or(DEFAULT_WAIT_SECONDS)
                .clamp(1, MAX_WAIT_SECONDS);
            TIMEOUT + Duration::from_secs(u64::from(seconds))
        }
        // The user's answer, then the keys typed one at a time.
        Op::SessionSend { .. } => {
            TIMEOUT
                + Duration::from_secs(u64::from(SEND_CONFIRM_SECONDS))
                + Duration::from_millis(50) * u32::try_from(MAX_SEND_KEYS).unwrap_or(u32::MAX)
        }
        // The user's answer, then the plugin written.
        Op::SkillSetup { .. } => {
            TIMEOUT * 4 + Duration::from_secs(u64::from(SKILL_CONFIRM_SECONDS))
        }
        _ => TIMEOUT,
    }
}

/// What a program outside termx is told.
pub const OUTSIDE_TERMX: &str = "not running inside termx: this talks to the termx window it runs in, \
and only works in a terminal of termx (where TERMX_SESSION_ID, TERMX_SOCKET and TERMX_TICKET are set)";

/// Why a request got no answer it could use.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// Not in a terminal of termx.
    OutsideTermx,
    /// termx is gone, or did not answer.
    Unreachable(String),
    /// termx answered no.
    Refused(WireError),
    /// The user pressed Ctrl+C.
    Interrupted,
}

impl Failure {
    /// For the user.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::OutsideTermx => OUTSIDE_TERMX.to_owned(),
            Self::Unreachable(why) => format!("could not reach termx: {why}"),
            Self::Refused(error) => error.message.clone(),
            Self::Interrupted => "interrupted".to_owned(),
        }
    }

    /// The kind of error, as `--json` and the MCP server name it.
    #[must_use]
    pub fn kind(&self) -> String {
        match self {
            Self::OutsideTermx => "outsideTermx".to_owned(),
            Self::Unreachable(_) => "unreachable".to_owned(),
            Self::Interrupted => "interrupted".to_owned(),
            Self::Refused(error) => serde_json::to_value(error.kind)
                .ok()
                .and_then(|kind| kind.as_str().map(str::to_owned))
                .unwrap_or_else(|| "other".to_owned()),
        }
    }
}

/// The termx this program runs in.
#[derive(Debug, Clone)]
pub struct Termx {
    target: Target,
}

impl Termx {
    /// From the environment: `None` outside termx.
    #[must_use]
    pub fn from_env(variable: impl Fn(&str) -> Option<String>) -> Option<Self> {
        Target::from_env(variable).map(|target| Self { target })
    }

    /// Asks `op`, and returns what termx answered when it said yes.
    ///
    /// # Errors
    ///
    /// [`Failure::Unreachable`] or [`Failure::Refused`].
    pub fn ask(&self, op: Op) -> Result<Response, Failure> {
        self.ask_until(op, &AtomicBool::new(false))
    }

    /// As [`ask`](Self::ask), giving up (and closing the connection, so that
    /// termx stops what it does for it) as soon as `cancel` is set.
    ///
    /// # Errors
    ///
    /// Those of [`ask`](Self::ask); [`Failure::Unreachable`] when cancelled.
    pub fn ask_until(&self, op: Op, cancel: &AtomicBool) -> Result<Response, Failure> {
        let timeout = deadline(&op);
        let line = Request::new(&self.target.ticket, op)
            .from_session(&self.target.session)
            .to_line();
        let response = client::send_cancellable(&self.target.socket, line, timeout, cancel)
            .map_err(|error| match error {
                client::ClientError::Cancelled => Failure::Interrupted,
                error => Failure::Unreachable(error.to_string()),
            })?;
        refusal(response)
    }

    /// Asks `op`, which streams, and gives `on_line` every line of it that
    /// is not a refusal, until it returns `false`, termx ends the stream,
    /// or `cancel` is set.
    ///
    /// # Errors
    ///
    /// [`Failure::Unreachable`], [`Failure::Refused`] (also for a refusal in
    /// the middle of the stream), [`Failure::Interrupted`].
    pub fn stream(
        &self,
        op: Op,
        cancel: &AtomicBool,
        mut on_line: impl FnMut(Response) -> bool,
    ) -> Result<(), Failure> {
        let line = Request::new(&self.target.ticket, op)
            .from_session(&self.target.session)
            .to_line();
        let mut refused = None;
        client::stream(
            &self.target.socket,
            line,
            TIMEOUT,
            cancel,
            |response| match refusal(response) {
                Ok(response) => on_line(response),
                Err(failure) => {
                    refused = Some(failure);
                    false
                }
            },
        )
        .map_err(|error| match error {
            client::ClientError::Cancelled => Failure::Interrupted,
            error => Failure::Unreachable(error.to_string()),
        })?;
        refused.map_or(Ok(()), Err)
    }
}

/// `response` when it says yes, else why not.
fn refusal(response: Response) -> Result<Response, Failure> {
    if response.ok {
        return Ok(response);
    }
    let mut error = response.error.unwrap_or(WireError {
        kind: ErrorKind::Other,
        message: "termx refused it".to_owned(),
        details: None,
    });
    if error.kind == ErrorKind::UnsupportedVersion {
        error.message =
            "this termx is older than this command: restart termx (or update it) to use it"
                .to_owned();
    }
    Err(Failure::Refused(error))
}

/// Asks `op` of the termx of `env`, or says it is not there; gives up when
/// `cancel` is set.
///
/// # Errors
///
/// [`Failure::OutsideTermx`], and those of [`Termx::ask_until`].
pub fn ask_until(
    env: &impl Fn(&str) -> Option<String>,
    op: Op,
    cancel: &AtomicBool,
) -> Result<Response, Failure> {
    Termx::from_env(env)
        .ok_or(Failure::OutsideTermx)?
        .ask_until(op, cancel)
}
