//! Talking to the termx a program runs in, for the `termx` command and its
//! MCP server: version 2 of the protocol, over the socket named by the
//! variables termx gives the programs of its terminals.

use std::time::Duration;

use termx_protocol::hook::Target;
use termx_protocol::{ErrorKind, Op, Request, Response, WireError, client};

/// How long termx may take to answer. Changing the configuration writes a
/// file; nothing takes longer than that.
pub const TIMEOUT: Duration = Duration::from_secs(10);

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
}

impl Failure {
    /// For the user.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::OutsideTermx => OUTSIDE_TERMX.to_owned(),
            Self::Unreachable(why) => format!("could not reach termx: {why}"),
            Self::Refused(error) => error.message.clone(),
        }
    }

    /// The kind of error, as `--json` and the MCP server name it.
    #[must_use]
    pub fn kind(&self) -> String {
        match self {
            Self::OutsideTermx => "outsideTermx".to_owned(),
            Self::Unreachable(_) => "unreachable".to_owned(),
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
        let line = Request::new(&self.target.ticket, op)
            .from_session(&self.target.session)
            .to_line();
        let response = client::send(&self.target.socket, line, TIMEOUT)
            .map_err(|error| Failure::Unreachable(error.to_string()))?;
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
}

/// Asks `op` of the termx of `env`, or says it is not there.
///
/// # Errors
///
/// [`Failure::OutsideTermx`], and those of [`Termx::ask`].
pub fn ask(env: &impl Fn(&str) -> Option<String>, op: Op) -> Result<Response, Failure> {
    Termx::from_env(env).ok_or(Failure::OutsideTermx)?.ask(op)
}
