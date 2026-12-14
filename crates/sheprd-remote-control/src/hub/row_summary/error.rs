//! Why the agent gave no summary; shown on the chat's row as it says.

use sheprd_chat_protocol::Agent;
use sheprd_client::one_shot;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    // keep-sorted start
    #[error(transparent)]
    Agent(#[from] one_shot::Error),
    #[error("too many summaries are running; try again in a moment")]
    Busy,
    #[error("Codex could not summarize this chat. Try again.")]
    Codex(#[source] one_shot::Error),
    #[error("Codex took too long to answer")]
    CodexTimeout,
    #[error("Codex gave no summary. {0}")]
    Fallback(#[source] one_shot::Error),
    #[error("Summary interrupted. Try again.")]
    Interrupted,
    #[error("{agent} {}", naming_reason(.source))]
    Naming {
        agent: &'static str,
        #[source]
        source: one_shot::Error,
    },
    // keep-sorted end
}

// The summary runner's own messages name Claude. Naming can use a different
// provider, and the phone should never see raw process or filesystem errors.
fn naming_reason(source: &one_shot::Error) -> &'static str {
    match source {
        one_shot::Error::Cancelled => "was stopped before it could suggest a name.",
        one_shot::Error::Empty => "returned no name. Try again after more conversation.",
        one_shot::Error::Api(_) | one_shot::Error::Failed => {
            "exited with an error. Check your sign-in on the computer and retry."
        }
        one_shot::Error::NoAgent => {
            "is unavailable for naming. Check that the CLI is installed and supports separate sessions."
        }
        one_shot::Error::Start(_) => "could not start. Check the CLI installation on the computer.",
        one_shot::Error::TimedOut => "took too long to suggest a name. Try again.",
    }
}

impl Error {
    pub(super) fn unanswered(requested: Agent, failure: one_shot::Unanswered) -> Self {
        match failure.agent {
            Agent::Codex => match failure.error {
                one_shot::Error::TimedOut => Self::CodexTimeout,
                error => Self::Codex(error),
            },
            _ if failure.agent != requested => Self::Fallback(failure.error),
            _ => Self::Agent(failure.error),
        }
    }

    pub(crate) fn reason(&self) -> String {
        let (Self::Agent(error) | Self::Fallback(error)) = self else {
            return self.to_string();
        };
        let reason = match error {
            one_shot::Error::Api(401) => "Sign in to Claude on this computer.",
            one_shot::Error::Api(403) => "Claude denied access. Check your account.",
            one_shot::Error::Api(429) => "Claude rate limit reached. Try again later.",
            one_shot::Error::Api(500..=599) => "Claude is unavailable. Try again later.",
            one_shot::Error::Failed => "Claude failed. Try again or check Claude on this computer.",
            _ => return self.to_string(),
        };
        if matches!(self, Self::Fallback(_)) {
            format!("Codex gave no summary. {reason}")
        } else {
            reason.to_owned()
        }
    }

    /// How a request that ran an agent answers this failure.
    pub(crate) fn status(&self) -> axum::http::StatusCode {
        use axum::http::StatusCode;
        match self {
            Self::Busy => StatusCode::TOO_MANY_REQUESTS,
            Self::CodexTimeout => StatusCode::GATEWAY_TIMEOUT,
            Self::Codex(_) | Self::Fallback(_) | Self::Interrupted => StatusCode::BAD_GATEWAY,
            Self::Agent(source) | Self::Naming { source, .. } => match source {
                one_shot::Error::NoAgent => StatusCode::CONFLICT,
                one_shot::Error::TimedOut => StatusCode::GATEWAY_TIMEOUT,
                one_shot::Error::Api(_)
                | one_shot::Error::Cancelled
                | one_shot::Error::Empty
                | one_shot::Error::Failed
                | one_shot::Error::Start(_) => StatusCode::BAD_GATEWAY,
            },
        }
    }
}
