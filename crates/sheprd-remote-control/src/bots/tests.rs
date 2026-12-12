use super::*;
use p256::ecdsa::{SigningKey, signature::Signer};

fn fixture(dir: &Path) -> Result<(Uuid, Uuid, SigningKey)> {
    let profile = Profile {
        name: "Kite".into(),
        model: "local".into(),
        memory: "owner-only".into(),
        ..Default::default()
    };
    let bot = owner(
        dir,
        Owner::Create {
            profile,
            revision: 0,
        },
    )?
    .bots[0]
        .id;
    let key = SigningKey::from_slice(&[7; 32]).map_err(|_| Error::Key)?;
    let view = owner(
        dir,
        Owner::Invite {
            bot,
            label: "Sam".into(),
            key: B64.encode(key.verifying_key().to_sec1_bytes().as_ref()),
            brief: "Write guides".into(),
            revision: 0,
        },
    )?;
    Ok((bot, view.invitations[0].id, key))
}
fn signed(grant: Uuid, key: &SigningKey, body: &str) -> Signed {
    let nonce = Uuid::new_v4();
    let message = format!("sheprd-bot-v1\n{grant}\n{nonce}\n{body}");
    let signature: Signature = key.sign(message.as_bytes());
    Signed {
        grant,
        nonce,
        body: body.into(),
        signature: B64.encode(signature.to_bytes()),
    }
}
fn start(dir: &Path, grant: Uuid, key: &SigningKey) -> Result<View> {
    recipient(dir, signed(grant, key, r#"{"op":"accept","revision":0}"#))?;
    recipient(dir, signed(grant, key, r#"{"op":"new","revision":1}"#))
}

#[test]
fn signed_requests_are_narrow_and_never_include_private_context() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (bot, g, key) = fixture(d)?;
    let mut changed = signed(g, &key, r#"{"op":"read"}"#);
    changed.body.push(' ');
    assert!(recipient(d, changed).is_err());
    assert!(recipient(d, signed(g, &key, r#"{"op":"list"}"#)).is_err());
    assert!(recipient(d, signed(g, &key, r#"{"op":"new","revision":0}"#)).is_err());
    let v = start(d, g, &key)?;
    let pulse = recipient(d, signed(g, &key, r#"{"op":"check"}"#))?;
    assert!(pulse.bots.is_empty() && pulse.chats.is_empty());
    assert!(!serde_json::to_string(&v)?.contains("owner-only"));
    assert_eq!(v.bots[0].profile.instructions, "Write guides");
    let s = Scope::Guest(g);
    let id = Uuid::new_v4();
    let send = || Chat::Send {
        chat: v.chats[0].id,
        id,
        revision: v.revision,
        text: "hello".into(),
    };
    let done = chat(d, s, send(), |p, turns, _| {
        assert!(p.memory.is_empty() && p.skill.is_empty() && turns.is_empty());
        Ok("guest-only".into())
    })?;
    assert_eq!(done.remaining, 3);
    assert!(chat(d, s, send(), |_, _, _| unreachable!()).is_err());
    assert!(!serde_json::to_string(&owner(d, Owner::Read { bot })?)?.contains("guest-only"));
    let other = owner(
        d,
        Owner::Chat {
            bot,
            request: Chat::New { revision: 1 },
        },
    )?;
    let request = Chat::Forget {
        revision: done.revision,
        chat: other.chats[0].id,
    };
    assert!(chat(d, s, request, model::answer).is_err());
    Ok(())
}

#[test]
fn revoking_an_inflight_turn_discards_the_result_and_the_chat() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (bot, g, key) = fixture(d)?;
    let v = start(d, g, &key)?;
    let send = Chat::Send {
        chat: v.chats[0].id,
        id: Uuid::new_v4(),
        revision: v.revision,
        text: "hello".into(),
    };
    let result = chat(d, Scope::Guest(g), send, |_, _, _| {
        owner(d, Owner::Revoke { bot, grant: g })?;
        Ok("discard".into())
    });
    assert!(matches!(result, Err(Error::Denied)));
    assert!(recipient(d, signed(g, &key, r#"{"op":"read"}"#)).is_err());
    Ok(())
}

#[test]
fn grant_budget_covers_every_conversation_and_errors() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (_, g, key) = fixture(d)?;
    let v = start(d, g, &key)?;
    let s = Scope::Guest(g);
    let v = chat(
        d,
        s,
        Chat::New {
            revision: v.revision,
        },
        model::answer,
    )?;
    for i in 0..5 {
        let current = chat(d, s, Chat::Read, model::answer)?;
        let send = Chat::Send {
            chat: v.chats[i % 2].id,
            id: Uuid::new_v4(),
            revision: current.revision,
            text: "hello".into(),
        };
        let result = chat(d, s, send, |_, _, _| Err(Error::Model));
        if i < 4 {
            assert!(matches!(result, Err(Error::Model)))
        } else {
            assert!(matches!(result, Err(Error::Limit)))
        }
    }
    Ok(())
}

#[test]
fn a_workspace_profile_survives_reopen_without_text_inference() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let request: Owner = serde_json::from_str(
        r#"{"op":"create","revision":0,"profile":{"name":"Kite","model":"","agent":"codex","folder":"/demo","skill":"Check links","memory":"Private note"}}"#,
    )?;
    let id = owner(d, request)?.bots[0].id;
    let read = owner(d, Owner::List)?;
    assert_eq!(read.bots[0].profile.folder, "/demo");
    assert_eq!(read.bots[0].profile.agent, "codex");
    assert!(matches!(
        owner(
            d,
            Owner::Chat {
                bot: id,
                request: Chat::New { revision: 0 }
            }
        ),
        Err(Error::Model)
    ));
    let mut p = read.bots[0].profile.clone();
    p.memory.clear();
    let update = || Owner::Edit {
        bot: id,
        profile: p.clone(),
        revision: 0,
    };
    owner(d, update())?;
    assert!(matches!(owner(d, update()), Err(Error::Conflict)));
    assert!(
        owner(d, Owner::Read { bot: id })?.bots[0]
            .profile
            .memory
            .is_empty()
    );
    Ok(())
}

#[test]
fn two_devices_cannot_cross_grants_or_resume_expired_history() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (bot, g, key) = fixture(d)?;
    let first = start(d, g, &key)?;
    let next = SigningKey::from_slice(&[8; 32]).map_err(|_| Error::Key)?;
    let invited = owner(
        d,
        Owner::Invite {
            bot,
            revision: 1,
            label: "Jo".into(),
            brief: "Public".into(),
            key: B64.encode(next.verifying_key().to_sec1_bytes().as_ref()),
        },
    )?;
    let second = &invited.invitations[1];
    let view = start(d, second.id, &next)?;
    assert!(recipient(d, signed(g, &next, r#"{"op":"read"}"#)).is_err());
    let op = Chat::Send {
        chat: first.chats[0].id,
        id: Uuid::new_v4(),
        revision: view.revision,
        text: "test".into(),
    };
    assert!(matches!(
        chat(d, Scope::Guest(second.id), op, |_, _, _| unreachable!()),
        Err(Error::Denied)
    ));
    store::read(d, |db, _| {
        assert!(matches!(
            db.view(Some(Scope::Guest(second.id)), second.expires),
            Err(Error::Denied)
        ));
        Ok(())
    })
}

#[test]
fn a_stopped_turn_cannot_overwrite_a_newer_turn() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (_, g, key) = fixture(d)?;
    let v = start(d, g, &key)?;
    let send = |revision| Chat::Send {
        chat: v.chats[0].id,
        id: Uuid::new_v4(),
        revision,
        text: "test".into(),
    };
    let scope = Scope::Guest(g);
    let result = chat(d, scope, send(v.revision), |_, _, _| {
        let reading = chat(d, scope, Chat::Read, model::answer)?;
        assert!(reading.busy);
        let stopped = chat(
            d,
            scope,
            Chat::Stop {
                revision: reading.revision,
            },
            model::answer,
        )?;
        chat(
            d,
            scope,
            send(stopped.revision),
            |_, _, _| Ok("kept".into()),
        )?;
        Ok("discarded".into())
    });
    assert!(matches!(result, Err(Error::Conflict)));
    let v = chat(d, scope, Chat::Read, model::answer)?;
    assert_eq!(v.chats[0].turns.len(), 1);
    assert_eq!(v.chats[0].turns[0].answer, "kept");
    Ok(())
}
