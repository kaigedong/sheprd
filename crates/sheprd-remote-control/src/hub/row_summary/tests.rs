use crate::hub::row_summary::*;

#[test]
fn running_summaries_are_bounded() {
    let slots: Vec<Slot> = (0..MAX_RUNNING).map(|_| Slot::take().unwrap()).collect();
    assert!(matches!(Slot::take(), Err(Error::Busy)));
    drop(slots);
    assert!(Slot::take().is_ok());
}

#[test]
fn failures_answer_with_their_own_status() {
    use axum::http::StatusCode;
    assert_eq!(Error::Busy.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        Error::from(one_shot::Error::NoAgent).status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        Error::from(one_shot::Error::TimedOut).status(),
        StatusCode::GATEWAY_TIMEOUT
    );
    assert_eq!(
        Error::from(one_shot::Error::Empty).status(),
        StatusCode::BAD_GATEWAY
    );
}

#[test]
fn summary_failures_name_the_right_agent_and_explain_recovery() {
    let reason = |requested, agent, error| {
        Error::unanswered(requested, one_shot::Unanswered { agent, error }).reason()
    };
    let codex = one_shot::summary_agent("Codex");
    let claude = one_shot::summary_agent("Claude");
    assert_eq!(
        reason(codex, codex, one_shot::Error::TimedOut),
        "Codex took too long to answer"
    );
    assert_eq!(
        reason(codex, claude, one_shot::Error::Api(429)),
        "Codex gave no summary. Claude rate limit reached. Try again later."
    );
    assert_eq!(
        reason(claude, claude, one_shot::Error::Api(401)),
        "Sign in to Claude on this computer."
    );
    assert_eq!(one_shot::summary_agent("codex"), Agent::Codex);
    assert_eq!(one_shot::summary_agent("Gemini"), Agent::Claude);
    assert_eq!(one_shot::summary_agent("unknown"), Agent::Claude);
}

#[test]
fn naming_failures_identify_the_selected_agent_and_keep_the_status() {
    use axum::http::StatusCode;
    use one_shot::Error as Failure;

    for (source, reason, status) in [
        (Failure::Cancelled, "was stopped", StatusCode::BAD_GATEWAY),
        (Failure::Empty, "returned no name", StatusCode::BAD_GATEWAY),
        (
            Failure::Failed,
            "exited with an error",
            StatusCode::BAD_GATEWAY,
        ),
        (Failure::NoAgent, "is unavailable", StatusCode::CONFLICT),
        (
            Failure::Start(std::io::Error::other("private path")),
            "could not start",
            StatusCode::BAD_GATEWAY,
        ),
        (
            Failure::TimedOut,
            "took too long",
            StatusCode::GATEWAY_TIMEOUT,
        ),
    ] {
        let error = Error::Naming {
            agent: "Codex",
            source,
        };
        let message = error.to_string();
        assert!(message.starts_with(&format!("Codex {reason}")), "{message}");
        assert!(!message.contains("Claude"));
        assert!(!message.contains("private path"));
        assert_eq!(error.status(), status);
    }
}
