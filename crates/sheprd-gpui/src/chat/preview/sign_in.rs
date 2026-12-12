//! The `sign-in` cases: a Codex chat whose turn failed because Codex is
//! signed out: as it read before the card (`sign-in-before`), with the card
//! offering its ways to sign in (`sign-in`), then the device code while
//! signing in (`sign-in-progress`).

use sheprd_chat_protocol::{
    AuthMethodKind, AuthOption, AuthPrompt, AuthState, Entry, EntryId, EntryKind, NoticeLevel,
    Transcript,
};

const SIGNED_OUT: &str = "Codex needs you to sign in: run `codex login` (401 Unauthorized)"; // i18n: data

pub(super) fn apply(transcript: &mut Transcript, case: &str) {
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                guest: None,
                text: "Make the review pass, fix all issues, and push.".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Notice {
                answers: Vec::new(),
                details: None,
                level: NoticeLevel::Error,
                text: SIGNED_OUT.into(),
            },
        },
    ];
    if case == "sign-in-before" {
        return;
    }
    let state = if case == "sign-in-progress" {
        AuthState::InProgress {
            method_id: "device_auth".into(),
            url: Some("https://auth.openai.com/codex/device".into()),
            user_code: Some("K7QM-4XTR".into()),
            instructions: "Open the sign-in link and enter code K7QM-4XTR. Sign-in will complete automatically.".into(), // i18n: data
            expects_code: false,
            code_label: None,
        }
    } else {
        AuthState::Required {
            message: SIGNED_OUT.into(),
        }
    };
    transcript.auth = Some(AuthPrompt {
        agent: "codex".into(),
        agent_name: "Codex".into(), // i18n: data
        methods: vec![
            AuthOption {
                id: "device_auth".into(),
                name: "Sign in with ChatGPT (Device Code)".into(), // i18n: data
                description: Some("Shows a short code to approve in your browser.".into()), // i18n: data
                kind: AuthMethodKind::DeviceCode,
            },
            AuthOption {
                id: "api_key".into(),
                name: "Use OpenAI API Key".into(), // i18n: data
                description: Some("Saves OPENAI_API_KEY securely on this computer.".into()), // i18n: data
                kind: AuthMethodKind::ApiKey,
            },
        ],
        state,
    });
}
