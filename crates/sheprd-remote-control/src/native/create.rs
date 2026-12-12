//! New workspaces and chats for the native app: what the form offers
//! (`GET /api/v2/new`), and creating either with an optional first
//! prompt, which is sent once the chat's program reports in. The phone may
//! name the mode and auto-accepting a chat starts with; those go first, so
//! the first prompt never runs in a mode the person did not pick.

pub(crate) mod creations;
mod finder;
mod inventory;
pub(super) mod sources;

pub(crate) use inventory::AgentChoice;
#[cfg(all(test, unix))]
pub(super) use inventory::list_inventory;
#[cfg(test)]
pub(super) use inventory::{list_agents, offered, parse_agents};
pub(crate) use sources::{Error as SourceError, new_sources};

use crate::hub;
use crate::web::{
    ApiError, Device, Folders, NEW_CHAT_WAIT, Shared, TypedFrom, check_new_workspace, folders,
    now_ms, parse_agent,
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{
    Agent, Attachment, Command, HostAgents, MAX_ATTACHMENTS, MAX_PROMPT_SIZE, OptionCategory,
    OptionKind, OptionValue, Origin, Rejection, Transcript,
};
use std::{
    future::Future,
    time::{Duration, Instant},
};

/// How often a chat still coming up is asked again for what it starts with.
const START_RETRY: Duration = Duration::from_millis(200);

/// What the new workspace and new chat forms offer.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct NewOptions {
    /// The agents installed on this computer, in Herdr's order.
    pub(crate) agents: Vec<AgentChoice>,
    /// This daemon answers quick questions (`find.ask`). One too old to
    /// leaves it out, and would look for the question as a search.
    #[serde(default)]
    pub(crate) asks: bool,
    /// Issue worktrees can use a client-generated creation ID.
    #[serde(default)]
    pub(crate) issue_tasks: bool,
    /// The home folder, where a workspace in no project starts; absent
    /// when this computer has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) home: Option<String>,
    /// Folders workspaces already use.
    pub(crate) recent: Vec<String>,
    /// Each project root with the folders in it.
    pub(crate) roots: Vec<Root>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Root {
    pub(crate) folders: Vec<String>,
    pub(crate) path: String,
}

impl NewOptions {
    #[cfg(test)]
    pub(crate) fn new(agents: &[Agent], folders: Folders) -> Self {
        Self::from_inventory(&HostAgents::from_agents(agents.iter().copied()), folders)
    }

    pub(crate) fn from_inventory(inventory: &HostAgents, folders: Folders) -> Self {
        let Folders {
            home,
            recent,
            roots,
        } = folders;
        Self {
            agents: inventory
                .agents
                .iter()
                .map(AgentChoice::from_info)
                .collect(),
            asks: true,
            issue_tasks: true,
            home,
            recent,
            roots: roots
                .into_iter()
                .map(|(path, folders)| Root { folders, path })
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct NewWorkspace {
    #[serde(default)]
    task: Option<IssueTask>,
    agent: String,
    /// Opaque upload ids from `POST /api/v2/uploads`, attached to the first prompt.
    #[serde(default)]
    attachments: Vec<String>,
    #[serde(default)]
    branch: String,
    cwd: String,
    /// A search that found nothing: the chat looks for what it meant and
    /// is temporary, its workspace closing with it.
    #[serde(default)]
    find: Option<finder::Request>,
    #[serde(default)]
    prompt: String,
    /// A workspace of its own even when one is already in `cwd`, for a
    /// chat outside any project.
    #[serde(default)]
    separate: bool,
    /// The Herdr 1 session to open it in, as `/api/v2/home` names it; the
    /// primary when absent or not followed.
    #[serde(default)]
    session: Option<String>,
    /// Where the worktree comes from instead of a new `branch`.
    #[serde(default)]
    source: Option<sources::Source>,
    #[serde(default)]
    start: Option<Start>,
    /// What the first pane runs.
    #[serde(default)]
    opens: Opens,
    /// The workspace's name; empty names it for its folder or branch.
    #[serde(default)]
    title: String,
}

/// A github.com issue reference from the phone. Only the operation ID
/// identifies a creation. No URLs, tokens or issue prose enter Git here.
#[derive(Debug, Deserialize)]
struct IssueTask {
    request: String,
    repository: String,
    number: u64,
}

impl IssueTask {
    fn validate(&self, title: Option<&str>) -> Result<(), ApiError> {
        let valid_part = |part: &str| {
            !matches!(part, "" | "." | "..")
                && part.len() <= 100
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        let key = format!("#{}", self.number);
        if self.number == 0
            || title.and_then(|t| t.split_whitespace().next()) != Some(key.as_str())
            || !self
                .repository
                .split_once('/')
                .is_some_and(|(owner, repo)| valid_part(owner) && valid_part(repo))
            || self.request.len() != 32
            || !self
                .request
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(ApiError::Invalid("invalid issue worktree reference"));
        }
        Ok(())
    }
}

/// What a new workspace's first pane runs, as the desktop's "Opens in".
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Opens {
    /// A chat with the request's agent.
    #[default]
    Chat,
    /// The checkout's shell, alone.
    Shell,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NewChat {
    agent: String,
    /// Opaque upload ids from `POST /api/v2/uploads`, attached to the first prompt.
    #[serde(default)]
    attachments: Vec<String>,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    start: Option<Start>,
}

/// What a new chat starts with, as picked on the phone or share sheet.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
pub(crate) struct Start {
    #[serde(default)]
    pub(crate) auto_accept: bool,
    /// The mode's id, or the choice's when `option` names a setting.
    #[serde(default)]
    pub(crate) mode: Option<String>,
    /// The agent's mode setting, for an agent that has one rather than
    /// the older list of modes.
    #[serde(default)]
    pub(crate) option: Option<String>,
    /// The model's choice id, if picked.
    #[serde(default)]
    pub(crate) model: Option<String>,
    /// The agent's model setting id (defaults to `"model"` when absent).
    #[serde(default)]
    pub(crate) model_option: Option<String>,
    /// The thinking / effort level choice id, if picked.
    #[serde(default)]
    pub(crate) thought_level: Option<String>,
    /// The agent's thinking-level setting id (defaults to `"effort"` when absent).
    #[serde(default)]
    pub(crate) thought_option: Option<String>,
}

impl Start {
    /// The commands that select model, thinking level, and mode, in order
    /// (model before thinking level, as thinking levels follow the model).
    fn selection_commands(&self) -> Vec<Command> {
        let mut commands = Vec::new();
        if let Some(id) = non_empty(&self.model) {
            commands.push(Command::SetOption {
                id: non_empty(&self.model_option).unwrap_or("model").to_owned(),
                value: OptionValue::Choice { id: id.to_owned() },
            });
        }
        if let Some(id) = non_empty(&self.thought_level) {
            commands.push(Command::SetOption {
                id: non_empty(&self.thought_option)
                    .unwrap_or("effort")
                    .to_owned(),
                value: OptionValue::Choice { id: id.to_owned() },
            });
        }
        if let Some(id) = non_empty(&self.mode) {
            commands.push(match non_empty(&self.option) {
                Some(option) => Command::SetOption {
                    id: option.to_owned(),
                    value: OptionValue::Choice { id: id.to_owned() },
                },
                None => Command::SetMode { id: id.to_owned() },
            });
        }
        commands
    }

    /// Whether `transcript` shows every model, thinking level, and mode this
    /// names as the current one.
    pub(crate) fn shown_in(&self, transcript: &Transcript) -> bool {
        if let Some(model) = non_empty(&self.model)
            && !option_shown(
                transcript,
                non_empty(&self.model_option),
                OptionCategory::Model,
                model,
            )
        {
            return false;
        }
        if let Some(thought) = non_empty(&self.thought_level)
            && !option_shown(
                transcript,
                non_empty(&self.thought_option),
                OptionCategory::ThoughtLevel,
                thought,
            )
        {
            return false;
        }
        let Some(mode) = non_empty(&self.mode) else {
            return true;
        };
        match non_empty(&self.option) {
            Some(id) => transcript.options.iter().any(|option| {
                option.id == id
                    && matches!(&option.kind, OptionKind::Select { current, .. } if current == mode)
            }),
            None => transcript
                .modes
                .as_ref()
                .is_some_and(|modes| modes.current == mode),
        }
    }
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn option_shown(
    transcript: &Transcript,
    id: Option<&str>,
    category: OptionCategory,
    wanted: &str,
) -> bool {
    transcript.options.iter().any(|option| {
        let matches_option = match id {
            Some(id) => option.id == id,
            None => option.category == category,
        };
        matches_option
            && matches!(&option.kind, OptionKind::Select { current, .. } if current == wanted)
    })
}

/// A workspace the phone created.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct CreatedWorkspace {
    /// The new chat's pane; `None` when it was not listed in time, and
    /// the phone finds it on home later.
    pub(crate) pane: Option<String>,
    /// Whether the first prompt was sent.
    pub(crate) prompted: bool,
    /// Whether the chat took the mode and auto-accepting it was asked to
    /// start with.
    pub(crate) started: bool,
    pub(crate) workspace: String,
}

/// A chat the phone started.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct CreatedChat {
    pub(crate) pane: Option<String>,
    pub(crate) prompted: bool,
    pub(crate) started: bool,
}

/// `GET /api/v2/new`.
pub(crate) async fn new_options(
    State(state): State<Shared>,
    _device: Device,
) -> Result<Json<NewOptions>, ApiError> {
    let layout = state.hub.layout();
    let folders = tokio::task::spawn_blocking(move || folders(&layout))
        .await
        .map_err(|_| ApiError::Folder)?;
    let inventory = if state.demo {
        HostAgents::from_agents(Agent::ALL.iter().copied())
    } else {
        inventory::offered_inventory(
            inventory::installed_inventory(state.hub.program().as_deref()).await,
        )
    };
    Ok(Json(NewOptions::from_inventory(&inventory, folders)))
}

/// What `sheprd-acp agents` lists, the same search that starts a chat, or
/// `None` when it could not say.
pub(crate) async fn installed_agents(program: Option<&std::path::Path>) -> Option<Vec<Agent>> {
    inventory::installed_inventory(program)
        .await
        .map(|inv| inv.agents.into_iter().map(|info| info.agent).collect())
}

/// `POST /api/v2/workspaces`: answers once the workspace is made and its
/// chat has its first prompt. `POST /api/v2/creations` runs the same in the
/// background.
pub(crate) async fn create_workspace(
    State(state): State<Shared>,
    device: Device,
    TypedFrom(origin): TypedFrom,
    Json(request): Json<NewWorkspace>,
) -> Result<Json<CreatedWorkspace>, ApiError> {
    let checked = check(&state, request).await?;
    let origin = TypedFrom::authenticated(origin, &device.0);
    Ok(Json(checked.create(&state, origin, |_| {}).await?))
}

/// A request that passed every check made before anything is created.
pub(crate) struct Checked {
    agent: Agent,
    attachments: Vec<Attachment>,
    branch: Option<String>,
    request: NewWorkspace,
    title: Option<String>,
}

/// Refuses what is wrong with `request` before anything is created, so a
/// background creation refuses it while the form is still open.
pub(crate) async fn check(state: &Shared, request: NewWorkspace) -> Result<Checked, ApiError> {
    check_prompt(&request.prompt)?;
    if state.demo && request.source.is_some() {
        return Err(ApiError::Invalid(
            "demo mode does not fetch pull requests or checkouts",
        ));
    }
    if let Some(find) = &request.find {
        find.check()?;
    }
    let attachments = resolve_attachments(state, &request.attachments)?;
    let title = check_title(&request.title)?.map(str::to_owned);
    if let Some(task) = &request.task {
        if request.find.is_some() || request.source.is_some() || request.branch.trim().is_empty() {
            return Err(ApiError::Invalid("an issue needs a worktree branch"));
        }
        task.validate(title.as_deref())?;
    }
    let (agent, branch) =
        check_new_workspace(state, &request.cwd, &request.branch, &request.agent).await?;
    Ok(Checked {
        agent,
        attachments,
        branch,
        request,
        title,
    })
}

impl Checked {
    /// The step a creation starts with.
    pub(crate) fn first_step(&self) -> creations::Step {
        match (&self.request.source, &self.branch) {
            (Some(sources::Source::Pull { .. }), _) => creations::Step::Fetching,
            (Some(sources::Source::Checkout { .. }), _) | (None, None) => creations::Step::Opening,
            (None, Some(_)) => creations::Step::CheckingOut,
        }
    }

    /// Creates the workspace, telling `step` what it does next.
    pub(crate) async fn create(
        self,
        state: &Shared,
        origin: Origin,
        step: impl Fn(creations::Step),
    ) -> Result<CreatedWorkspace, ApiError> {
        let Self {
            agent,
            attachments,
            mut branch,
            request,
            title,
        } = self;
        let (mut base, mut checkout) = (None, None);
        if let Some(source) = request.source.clone() {
            let cwd = std::path::PathBuf::from(&request.cwd);
            match source {
                sources::Source::Pull {
                    number,
                    head,
                    head_owner,
                } => {
                    step(creations::Step::Fetching);
                    let fetched = tokio::task::spawn_blocking(move || {
                        sources::fetch_pull(&cwd, number, &head, head_owner.as_deref())
                    })
                    .await
                    .map_err(|_| ApiError::Folder)??;
                    branch = Some(fetched.branch);
                    base = Some(fetched.base);
                }
                sources::Source::Checkout { path } => {
                    let found =
                        tokio::task::spawn_blocking(move || sources::checkout_of(&cwd, &path))
                            .await
                            .map_err(|_| ApiError::Folder)??;
                    branch = None;
                    checkout = Some(found);
                }
            }
        }
        step(if branch.is_some() {
            creations::Step::CheckingOut
        } else {
            creations::Step::Opening
        });
        let shell = request.opens == Opens::Shell;
        let find = match request.find {
            Some(find) if !shell => find.write().await,
            _ => None,
        };
        let created = state
            .hub
            .create_finder(
                hub::NewWorkspace {
                    agent,
                    base: base.as_deref(),
                    branch: branch.as_deref(),
                    checkout: checkout.as_deref(),
                    cwd: &request.cwd,
                    separate: request.separate,
                    session: request.session.as_deref(),
                    shell,
                    title: title.as_deref(),
                },
                find.as_deref(),
            )
            .await?;
        if shell {
            return Ok(CreatedWorkspace {
                pane: Some(created.pane),
                prompted: false,
                started: true,
                workspace: created.workspace,
            });
        }
        if find.is_some() {
            finder::close_when_done(state, created.workspace.clone(), created.pane.clone());
        }
        step(creations::Step::StartingChat);
        let opened = open(
            state,
            created.pane,
            request.start,
            request.prompt,
            attachments,
            origin,
        )
        .await;
        // The chat removed its file as it started; one that did not start
        // leaves nothing behind.
        drop(find);
        Ok(CreatedWorkspace {
            pane: opened.pane,
            prompted: opened.prompted,
            started: opened.started,
            workspace: created.workspace,
        })
    }
}

/// `POST /api/v2/workspaces/{workspace}/chats`.
pub(crate) async fn start_chat(
    State(state): State<Shared>,
    device: Device,
    TypedFrom(origin): TypedFrom,
    Path(workspace): Path<String>,
    Json(request): Json<NewChat>,
) -> Result<Json<CreatedChat>, ApiError> {
    check_prompt(&request.prompt)?;
    let attachments = resolve_attachments(&state, &request.attachments)?;
    let agent = parse_agent(&request.agent)?;
    let pane = state.hub.start_chat(&workspace, agent, None).await?;
    let opened = open(
        &state,
        pane,
        request.start,
        request.prompt,
        attachments,
        TypedFrom::authenticated(origin, &device.0),
    )
    .await;
    Ok(Json(CreatedChat {
        pane: opened.pane,
        prompted: opened.prompted,
        started: opened.started,
    }))
}

/// What `POST /api/v2/workspaces/{workspace}/terminals` answers.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct CreatedTerminal {
    pub(crate) pane: String,
}

/// `POST /api/v2/workspaces/{workspace}/terminals`: a shell tab in it,
/// which a workspace with nothing in it yet has no pane to ask for.
pub(crate) async fn new_terminal(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
) -> Result<Json<CreatedTerminal>, ApiError> {
    if state.hub.layout().workspace(&workspace).is_none() {
        return Err(ApiError::NotFound);
    }
    let pane = state.hub.new_terminal(&workspace).await?;
    Ok(Json(CreatedTerminal { pane }))
}

/// Refuses a first prompt the chat would refuse anyway, before anything
/// is created.
fn check_prompt(prompt: &str) -> Result<(), ApiError> {
    if prompt.len() > MAX_PROMPT_SIZE {
        return Err(ApiError::Invalid("the prompt is too long"));
    }
    Ok(())
}

/// Validates and resolves opaque upload ids from `POST /api/v2/uploads` into
/// private image paths before creating a workspace or chat.
fn resolve_attachments(state: &Shared, ids: &[String]) -> Result<Vec<Attachment>, ApiError> {
    if ids.len() > MAX_ATTACHMENTS {
        return Err(ApiError::Invalid("too many attachments"));
    }
    let raw: Vec<Attachment> = ids
        .iter()
        .map(|id| Attachment { path: id.clone() })
        .collect();
    Ok(state.uploads.resolve(&raw, now_ms())?)
}

/// The workspace name a request gives, trimmed: `None` when blank, and
/// refused when longer than a workspace name may be or holding control
/// characters, which no row could show.
pub(crate) fn check_title(title: &str) -> Result<Option<&str>, ApiError> {
    let title = title.trim();
    if title.chars().count() > sheprd_session::saved::MAX_LABEL_CHARS {
        return Err(ApiError::Invalid("the title is too long"));
    }
    if title.chars().any(char::is_control) {
        return Err(ApiError::Invalid(
            "the title cannot hold control characters",
        ));
    }
    Ok((!title.is_empty()).then_some(title))
}

/// How opening a new chat went.
struct Opened {
    /// The pane, if it was listed in time.
    pane: Option<String>,
    prompted: bool,
    started: bool,
}

/// Waits for the chat in `pane` to be listed, gives it `start`, then sends
/// `prompt` and `attachments` unless both are empty. A failure here is not
/// an error: the workspace or chat exists either way, and the phone opens it
/// to try again. A prompt is held back unless the chat shows it took `start`,
/// so it cannot run in a model or mode the person did not pick.
async fn open(
    state: &Shared,
    pane: String,
    start: Option<Start>,
    prompt: String,
    attachments: Vec<Attachment>,
    origin: Origin,
) -> Opened {
    if !state.hub.chat_ready(&pane, NEW_CHAT_WAIT).await {
        return Opened {
            pane: None,
            prompted: false,
            started: false,
        };
    }
    let started = match start {
        Some(start) => {
            apply_start(
                &start,
                NEW_CHAT_WAIT,
                |command| state.hub.command(&pane, command),
                || {
                    state
                        .hub
                        .chat(&pane)
                        .is_some_and(|chat| chat.read(|transcript| start.shown_in(transcript)))
                },
            )
            .await
        }
        None => true,
    };
    if !started || (prompt.trim().is_empty() && attachments.is_empty()) {
        return Opened {
            pane: Some(pane),
            prompted: false,
            started,
        };
    }
    let sent = state
        .hub
        .command(
            &pane,
            Command::Prompt {
                text: prompt,
                attachments,
                origin: Some(origin),
            },
        )
        .await;
    Opened {
        pane: Some(pane),
        prompted: matches!(sent, Ok(None)),
        started,
    }
}

/// Sends `start`'s commands through `send`, and says whether the chat took
/// them all. Its acknowledgement of a model, thinking level, or mode only
/// says the request went to the agent, which may still refuse it, so they
/// count once `shown` sees them in the transcript. Without them a chat does
/// not auto-accept: that would run tools in a mode nobody picked. All of it
/// shares `wait`.
pub(crate) async fn apply_start<F>(
    start: &Start,
    wait: Duration,
    mut send: impl FnMut(Command) -> F,
    mut shown: impl FnMut() -> bool,
) -> bool
where
    F: Future<Output = hub::Result<Option<Rejection>>>,
{
    let deadline = Instant::now() + wait;
    let commands = start.selection_commands();
    if !commands.is_empty() {
        for command in commands {
            if !send_once_up(command, deadline, &mut send).await {
                return false;
            }
        }
        while !shown() {
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(START_RETRY).await;
        }
    }
    if !start.auto_accept {
        return true;
    }
    send_once_up(Command::SetAutoAccept { on: true }, deadline, &mut send).await
}

/// Sends `command` until the chat takes it or `deadline` passes. A new chat
/// is listed before its connection is up, and a session refuses its mode
/// until it has started; both pass, so they are asked again, which the
/// mode and auto-accept commands allow. Any other answer is final.
async fn send_once_up<F>(
    command: Command,
    deadline: Instant,
    send: &mut impl FnMut(Command) -> F,
) -> bool
where
    F: Future<Output = hub::Result<Option<Rejection>>>,
{
    loop {
        match send(command.clone()).await {
            Ok(None) => return true,
            Ok(Some(Rejection::NotReady)) | Err(hub::Error::ChatUnavailable)
                if Instant::now() < deadline =>
            {
                tokio::time::sleep(START_RETRY).await;
            }
            Ok(Some(_)) | Err(_) => return false,
        }
    }
}
