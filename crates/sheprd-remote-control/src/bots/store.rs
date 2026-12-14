use super::*;
use std::{
    fs::{self, File},
    io::{Read, Write},
};

const LIMIT: u64 = 32 * 1024 * 1024;
const DAY: u64 = 86400;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Store {
    revision: u64,
    last_write: u64,
    bots: Vec<Personal>,
    grants: Vec<Grant>,
    #[serde(default)]
    budget: Budget,
}

#[derive(Serialize, Deserialize)]
struct Personal {
    bot: Bot,
    session: Session,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Grant {
    bot: Uuid,
    invite: Invitation,
    #[serde(default)]
    backend: Backend,
    model: String,
    #[serde(default)]
    endpoint: String,
    #[serde(default)]
    agent: String,
    #[serde(default)]
    acp_command: Vec<String>,
    name: String,
    pub(super) key: String,
    session: Session,
}

impl Grant {
    fn guest_model_label(&self) -> String {
        if !self.model.is_empty() {
            return self.model.clone();
        }
        if self.backend == Backend::Acp {
            if !self.acp_command.is_empty() {
                return "ACP".to_owned();
            }
            if let Ok(agent) = self.agent.parse::<sheprd_chat_protocol::Agent>() {
                return agent.display_name().to_owned();
            }
            return "ACP".to_owned();
        }
        String::new()
    }

    fn guest_agent_label(&self) -> String {
        if self.backend == Backend::Acp && self.acp_command.is_empty() {
            self.agent.clone()
        } else {
            String::new()
        }
    }

    fn runtime(&self) -> Runtime {
        Runtime {
            name: self.name.clone(),
            backend: self.backend,
            model: self.model.clone(),
            endpoint: self.endpoint.clone(),
            agent: self.agent.clone(),
            acp_command: self.acp_command.clone(),
            instructions: self.invite.brief.clone(),
            skill: String::new(),
            memory: String::new(),
            is_guest: true,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Session {
    pub(super) revision: u64,
    chats: Vec<Conversation>,
    budget: Budget,
    pub(super) lease: Option<Lease>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Lease {
    token: Uuid,
    pub(super) until: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Budget {
    day: u64,
    used: u8,
}
impl Budget {
    fn left(&self, at: u64, cap: u8) -> u8 {
        if self.day == at / DAY {
            cap.saturating_sub(self.used)
        } else {
            cap
        }
    }
    fn charge(&mut self, at: u64, cap: u8) -> Result<()> {
        let left = self.left(at, cap);
        if left == 0 {
            return Err(Error::Limit);
        }
        self.day = at / DAY;
        self.used = cap - left + 1;
        Ok(())
    }
}

impl Session {
    pub(super) fn thread(&mut self, id: Uuid) -> Result<&mut Conversation> {
        self.chats
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Error::Denied)
    }
    fn busy(&self, at: u64) -> bool {
        self.lease.is_some_and(|l| l.until > at)
    }
    fn verify(&self, rev: u64) -> Result<()> {
        if self.revision != rev {
            Err(Error::Conflict)
        } else {
            Ok(())
        }
    }
}

impl Store {
    pub(super) fn grant(&self, id: Uuid, at: u64) -> Result<&Grant> {
        self.grants
            .iter()
            .find(|g| g.invite.id == id && g.invite.expires > at)
            .ok_or(Error::Denied)
    }
    fn personal(&mut self, id: Uuid) -> Result<&mut Personal> {
        self.bots
            .iter_mut()
            .find(|b| b.bot.id == id)
            .ok_or(Error::Denied)
    }
    pub(super) fn session(&mut self, scope: Scope, at: u64) -> Result<&mut Session> {
        Ok(match scope {
            Scope::Owner(id) => &mut self.personal(id)?.session,
            Scope::Guest(id) => {
                &mut self
                    .grants
                    .iter_mut()
                    .find(|g| g.invite.id == id && g.invite.accepted && g.invite.expires > at)
                    .ok_or(Error::Denied)?
                    .session
            }
        })
    }

    fn runtime(&self, scope: Scope, at: u64) -> Result<Runtime> {
        match scope {
            Scope::Owner(id) => {
                let p = &self
                    .bots
                    .iter()
                    .find(|b| b.bot.id == id)
                    .ok_or(Error::Denied)?
                    .bot
                    .profile;
                Ok(Runtime {
                    name: p.name.clone(),
                    backend: p.backend,
                    model: p.model.clone(),
                    endpoint: p.endpoint.clone(),
                    agent: p.agent.clone(),
                    acp_command: p.acp_command.clone(),
                    instructions: p.instructions.clone(),
                    skill: p.skill.clone(),
                    memory: p.memory.clone(),
                    is_guest: false,
                })
            }
            Scope::Guest(id) => Ok(self.grant(id, at)?.runtime()),
        }
    }

    pub(super) fn view(&self, scope: Option<Scope>, at: u64) -> Result<View> {
        let mut v = View::default();
        let (s, cap) = match scope {
            None => {
                v.revision = self.revision;
                v.bots = self.bots.iter().map(|b| b.bot.clone()).collect();
                return Ok(v);
            }
            Some(Scope::Owner(id)) => {
                let b = self
                    .bots
                    .iter()
                    .find(|b| b.bot.id == id)
                    .ok_or(Error::Denied)?;
                v.bots.push(b.bot.clone());
                v.accepted = true;
                for g in self
                    .grants
                    .iter()
                    .filter(|g| g.bot == id && g.invite.expires > at)
                {
                    let mut info = g.invite.clone();
                    info.remaining = g.session.budget.left(at, 4);
                    v.invitations.push(info)
                }
                (&b.session, 12)
            }
            Some(Scope::Guest(id)) => {
                let grant = self.grant(id, at)?;
                v.bots.push(Bot {
                    id,
                    profile: Profile {
                        name: grant.name.clone(),
                        backend: grant.backend,
                        model: grant.guest_model_label(),
                        agent: grant.guest_agent_label(),
                        instructions: grant.invite.brief.clone(),
                        ..Profile::default()
                    },
                });
                v.accepted = grant.invite.accepted;
                v.expires = grant.invite.expires;
                (&grant.session, 4)
            }
        };
        v.busy = s.busy(at);
        v.revision = s.revision;
        v.remaining = s.budget.left(at, cap).min(self.budget.left(at, 80));
        if v.accepted {
            v.chats = s.chats.clone()
        }
        Ok(v)
    }

    pub(super) fn change(&mut self, action: Owner, at: u64) -> Result<View> {
        let id = match action {
            Owner::Create { profile, revision } => {
                profile.validate()?;
                if revision != self.revision {
                    return Err(Error::Conflict);
                }
                if self.bots.len() >= 16 {
                    return Err(Error::Limit);
                }
                let id = Uuid::new_v4();
                self.bots.push(Personal {
                    bot: Bot { id, profile },
                    session: Session::default(),
                });
                id
            }
            Owner::Edit {
                bot,
                profile,
                revision,
            } => {
                profile.validate()?;
                let b = self.personal(bot)?;
                b.session.verify(revision)?;
                if b.session.busy(at) {
                    return Err(Error::Busy);
                }
                // A different backend or model must not inherit an existing transcript.
                if !b.bot.profile.same_runtime(&profile) && !b.session.chats.is_empty() {
                    return Err(Error::Conflict);
                }
                b.bot.profile = profile;
                b.session.revision += 1;
                bot
            }
            Owner::Delete { bot, revision } => {
                self.personal(bot)?.session.verify(revision)?;
                self.bots.retain(|b| b.bot.id != bot);
                self.grants.retain(|g| g.bot != bot);
                self.revision += 1;
                return self.view(None, at);
            }
            Owner::Invite {
                bot,
                label,
                key: public,
                brief,
                revision,
            } => {
                key(&public)?;
                check(&label, 64)?;
                check(&brief, 2048)?;
                if label.trim().is_empty() || brief.trim().is_empty() {
                    return Err(Error::Invalid);
                }
                if self.grants.len() >= 16 {
                    return Err(Error::Limit);
                }
                let b = self.personal(bot)?;
                b.session.verify(revision)?;
                b.session.revision += 1;
                if !b.bot.profile.has_text_backend() {
                    return Err(Error::Model);
                }
                let g = Grant {
                    bot,
                    key: public,
                    backend: b.bot.profile.backend,
                    model: b.bot.profile.model.clone(),
                    endpoint: b.bot.profile.endpoint.clone(),
                    agent: b.bot.profile.agent.clone(),
                    acp_command: b.bot.profile.acp_command.clone(),
                    name: b.bot.profile.name.clone(),
                    invite: Invitation {
                        id: Uuid::new_v4(),
                        label,
                        brief,
                        expires: at + 7 * DAY,
                        accepted: false,
                        remaining: 4,
                    },
                    session: Session::default(),
                };
                self.grants.push(g);
                bot
            }
            Owner::Revoke { bot, grant } => {
                self.grants.retain(|g| g.bot != bot || g.invite.id != grant);
                self.personal(bot)?.session.revision += 1;
                bot
            }
            _ => return Err(Error::Invalid),
        };
        self.revision += 1;
        self.view(Some(Scope::Owner(id)), at)
    }

    pub(super) fn manage(&mut self, scope: Scope, op: Chat, at: u64) -> Result<View> {
        match op {
            Chat::Accept { revision } => {
                let Scope::Guest(id) = scope else {
                    return Err(Error::Denied);
                };
                let g = self
                    .grants
                    .iter_mut()
                    .find(|g| g.invite.id == id && !g.invite.accepted && g.invite.expires > at)
                    .ok_or(Error::Denied)?;
                g.session.verify(revision)?;
                g.invite.accepted = true;
                g.session.revision += 1;
            }
            Chat::New { revision } => {
                if let Scope::Owner(bot) = scope
                    && !self.personal(bot)?.bot.profile.has_text_backend()
                {
                    return Err(Error::Model);
                }
                let s = self.session(scope, at)?;
                s.verify(revision)?;
                if s.chats.len() >= 8 {
                    return Err(Error::Limit);
                }
                s.chats.insert(
                    0,
                    Conversation {
                        id: Uuid::new_v4(),
                        turns: Vec::new(),
                    },
                );
                s.revision += 1;
            }
            Chat::Forget { chat, revision } => {
                let s = self.session(scope, at)?;
                s.verify(revision)?;
                if s.busy(at) {
                    return Err(Error::Busy);
                }
                s.thread(chat)?;
                s.chats.retain(|c| c.id != chat);
                s.revision += 1;
            }
            Chat::Stop { revision } => {
                let s = self.session(scope, at)?;
                s.verify(revision)?;
                s.lease = None;
                s.revision += 1;
            }
            _ => return Err(Error::Invalid),
        }
        self.view(Some(scope), at)
    }

    pub(super) fn reserve(
        &mut self,
        scope: Scope,
        chat: Uuid,
        id: Uuid,
        revision: u64,
        at: u64,
    ) -> Result<(Runtime, Vec<Turn>, Lease)> {
        let view = self.view(Some(scope), at)?;
        if !view.accepted {
            return Err(Error::Denied);
        }
        if view.busy {
            return Err(Error::Busy);
        }
        let runtime = self.runtime(scope, at)?;
        if !runtime.ready() {
            return Err(Error::Model);
        }
        self.budget.charge(at, 80)?;
        let s = self.session(scope, at)?;
        s.verify(revision)?;
        if s.chats.iter().flat_map(|c| &c.turns).any(|t| t.id == id) {
            return Err(Error::Conflict);
        }
        let history = s.thread(chat)?.turns.clone();
        s.budget.charge(
            at,
            if matches!(scope, Scope::Guest(_)) {
                4
            } else {
                12
            },
        )?;
        let lease = Lease {
            token: Uuid::new_v4(),
            until: at + 65,
        };
        s.lease = Some(lease);
        s.revision += 1;
        Ok((runtime, history, lease))
    }
}

fn transaction<T>(
    dir: &Path,
    save: bool,
    run: impl FnOnce(&mut Store, u64) -> Result<T>,
) -> Result<T> {
    let root = dir.join("bots-v1");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(&root)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("lock"))?;
    lock.lock()?;
    let path = root.join("data.json");
    let mut db: Store = match File::open(&path) {
        Ok(file) => {
            if file.metadata()?.len() > LIMIT {
                return Err(Error::Limit);
            }
            let mut data = Vec::new();
            file.take(LIMIT + 1).read_to_end(&mut data)?;
            serde_json::from_slice(&data)?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Store::default(),
        Err(e) => return Err(e.into()),
    };
    let at = now()?;
    if at < db.last_write {
        return Err(Error::Clock);
    }
    db.grants.retain(|g| g.invite.expires > at);
    let result = run(&mut db, at)?;
    if save {
        db.last_write = at;
        let bytes = serde_json::to_vec(&db)?;
        if bytes.len() as u64 > LIMIT {
            return Err(Error::Limit);
        }
        let mut file = tempfile::NamedTempFile::new_in(&root)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
        #[cfg(unix)]
        File::open(root)?.sync_all()?;
    }
    Ok(result)
}

pub(super) fn read<T>(dir: &Path, run: impl FnOnce(&Store, u64) -> Result<T>) -> Result<T> {
    transaction(dir, false, |db, at| run(db, at))
}

pub(super) fn write<T>(dir: &Path, run: impl FnOnce(&mut Store, u64) -> Result<T>) -> Result<T> {
    transaction(dir, true, run)
}
