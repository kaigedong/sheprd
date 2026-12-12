//! New workspaces made in the background (`POST /api/v2/creations`), so a
//! phone hears at once that one was asked for and follows each step with
//! `GET /api/v2/creations/{id}`. Git can take many seconds to check out a
//! large repository, and a request held open that long says nothing.
//!
//! The request is checked before it is accepted, so a refusal reaches the
//! form that sent it. Each creation is only shown to the device that asked
//! for it, and kept for a while once it ends so a phone that lost its link
//! still learns how it went.

use super::{CreatedWorkspace, NewWorkspace, check};
use crate::control::DeviceId;
use crate::web::{ApiError, Device, Shared, TypedFrom};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Creations one device may have running at once.
const RUNNING_PER_DEVICE: usize = 4;
/// Creations kept in all, running or ended.
const KEPT: usize = 64;
/// How long an ended creation stays readable.
const KEEP_ENDED: Duration = Duration::from_secs(10 * 60);

/// What a creation is doing, or how it ended.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Step {
    /// Fetching a pull request's branch.
    Fetching,
    /// Git is checking out the worktree's files.
    CheckingOut,
    /// Opening a folder or a checkout that exists.
    Opening,
    /// The workspace exists; its chat is starting and taking its prompt.
    StartingChat,
    Done,
    Failed,
}

/// What `GET /api/v2/creations/{id}` answers.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Status {
    pub(crate) step: Step,
    /// Since the creation was accepted.
    pub(crate) elapsed_ms: u64,
    /// Once `Done`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) created: Option<CreatedWorkspace>,
    /// Once `Failed`: what the form would have shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// What `POST /api/v2/creations` answers.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Accepted {
    pub(crate) id: String,
    pub(crate) step: Step,
}

#[derive(Debug)]
struct Creation {
    device: DeviceId,
    started: Instant,
    step: Step,
    created: Option<CreatedWorkspace>,
    error: Option<String>,
    ended: Option<Instant>,
}

impl Creation {
    fn status(&self, now: Instant) -> Status {
        let end = self.ended.unwrap_or(now);
        Status {
            step: self.step,
            elapsed_ms: u64::try_from(end.saturating_duration_since(self.started).as_millis())
                .unwrap_or(u64::MAX),
            created: self.created.clone(),
            error: self.error.clone(),
        }
    }
}

/// Every creation this daemon runs or ran lately.
#[derive(Debug, Default)]
pub(crate) struct Creations {
    next: AtomicU64,
    all: Mutex<HashMap<String, Creation>>,
}

/// Why a creation was not accepted.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Refused {
    Busy,
}

impl Creations {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Creation>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts keeping a creation for `device`, at `step`.
    pub(crate) fn begin(
        &self,
        device: &DeviceId,
        step: Step,
        now: Instant,
        task: Option<&str>,
    ) -> Result<String, Refused> {
        let mut all = self.all();
        all.retain(|_, creation| {
            creation
                .ended
                .is_none_or(|ended| now.saturating_duration_since(ended) < KEEP_ENDED)
        });
        let running = all
            .values()
            .filter(|creation| &creation.device == device && creation.ended.is_none())
            .count();
        if running >= RUNNING_PER_DEVICE {
            return Err(Refused::Busy);
        }
        // Check before eviction. A repeated POST must never replace a
        // running job or cause a second agent launch while the job is kept.
        let id = task.map_or_else(
            || format!("c{}", self.next.fetch_add(1, Ordering::Relaxed) + 1),
            |request| format!("t{request}"),
        );
        if all.contains_key(&id) {
            return Err(Refused::Busy);
        }
        if all.len() >= KEPT {
            // The oldest ended one makes room; with none ended, all are
            // running and the daemon is busy enough.
            let oldest = all
                .iter()
                .filter_map(|(id, creation)| creation.ended.map(|ended| (ended, id.clone())))
                .min()
                .map(|(_, id)| id)
                .ok_or(Refused::Busy)?;
            all.remove(&oldest);
        }
        all.insert(
            id.clone(),
            Creation {
                device: device.clone(),
                started: now,
                step,
                created: None,
                error: None,
                ended: None,
            },
        );
        Ok(id)
    }

    /// Records the step a running creation reached.
    pub(crate) fn step(&self, id: &str, step: Step) {
        let mut all = self.all();
        if let Some(creation) = all.get_mut(id).filter(|c| c.ended.is_none()) {
            creation.step = step;
        }
    }

    /// Records how a creation ended.
    pub(crate) fn end(&self, id: &str, outcome: Result<CreatedWorkspace, String>, now: Instant) {
        let mut all = self.all();
        let Some(creation) = all.get_mut(id).filter(|c| c.ended.is_none()) else {
            return;
        };
        match outcome {
            Ok(created) => {
                creation.step = Step::Done;
                creation.created = Some(created);
            }
            Err(error) => {
                creation.step = Step::Failed;
                creation.error = Some(error);
            }
        }
        creation.ended = Some(now);
    }

    /// The creation `id` as `device` may see it: another device's is not
    /// found.
    pub(crate) fn status(&self, device: &DeviceId, id: &str, now: Instant) -> Option<Status> {
        self.all()
            .get(id)
            .filter(|creation| &creation.device == device)
            .map(|creation| creation.status(now))
    }
}

/// `POST /api/v2/creations`: checks the request, then creates the
/// workspace in the background.
pub(crate) async fn start(
    State(state): State<Shared>,
    device: Device,
    TypedFrom(origin): TypedFrom,
    Json(request): Json<NewWorkspace>,
) -> Result<(StatusCode, Json<Accepted>), ApiError> {
    let checked = check(&state, request).await?;
    let step = checked.first_step();
    let id = state
        .creations
        .begin(
            &device.0,
            step,
            Instant::now(),
            checked
                .request
                .task
                .as_ref()
                .map(|task| task.request.as_str()),
        )
        .map_err(|Refused::Busy| ApiError::Invalid("too many workspaces are being created"))?;
    let origin = TypedFrom::authenticated(origin, &device.0);
    let (task_state, task_id) = (state.clone(), id.clone());
    tokio::spawn(async move {
        let started = Instant::now();
        let outcome = checked
            .create(&task_state, origin, |step| {
                task_state.creations.step(&task_id, step);
            })
            .await;
        let outcome = outcome.map_err(|error| {
            tracing::warn!(%error, "A phone's new workspace failed");
            error.to_string()
        });
        tracing::info!(
            ok = outcome.is_ok(),
            elapsed_ms = started.elapsed().as_millis(),
            "A phone's new workspace ended"
        );
        task_state.creations.end(&task_id, outcome, Instant::now());
    });
    Ok((StatusCode::ACCEPTED, Json(Accepted { id, step })))
}

/// `GET /api/v2/creations/{id}`.
pub(crate) async fn status(
    State(state): State<Shared>,
    device: Device,
    Path(id): Path<String>,
) -> Result<Json<Status>, ApiError> {
    state
        .creations
        .status(&device.0, &id, Instant::now())
        .map(Json)
        .ok_or(ApiError::NotFound)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn created() -> CreatedWorkspace {
        CreatedWorkspace {
            pane: Some("p1".into()),
            prompted: true,
            started: true,
            workspace: "w1".into(),
        }
    }

    #[test]
    fn a_creation_moves_through_its_steps_and_keeps_its_outcome() {
        let creations = Creations::default();
        let phone = DeviceId("phone".into());
        let now = Instant::now();
        let id = creations
            .begin(&phone, Step::CheckingOut, now, None)
            .unwrap();
        creations.step(&id, Step::StartingChat);
        let later = now + Duration::from_secs(3);
        let status = creations.status(&phone, &id, later).unwrap();
        assert_eq!(status.step, Step::StartingChat);
        assert_eq!(status.elapsed_ms, 3_000);
        creations.end(&id, Ok(created()), later);
        // Ended, its time stops, and a late step cannot move it.
        creations.step(&id, Step::CheckingOut);
        let status = creations
            .status(&phone, &id, later + Duration::from_secs(5))
            .unwrap();
        assert_eq!(status.step, Step::Done);
        assert_eq!(status.elapsed_ms, 3_000);
        assert_eq!(status.created, Some(created()));
    }

    #[test]
    fn an_issue_launch_can_be_found_after_a_lost_answer_without_repeating_it() {
        let creations = Creations::default();
        let phone = DeviceId("phone".into());
        let now = Instant::now();
        let mut task = super::super::IssueTask {
            request: "0123456789abcdef0123456789abcdef".into(),
            repository: "luma/atlas".into(),
            number: 42,
        };
        assert!(task.validate(Some("#42 Work")).is_ok());
        assert!(task.validate(Some("#420 Other")).is_err());
        let key = Some(task.request.as_str());
        let id = creations
            .begin(&phone, Step::CheckingOut, now, key)
            .unwrap();
        assert_eq!(id, format!("t{}", task.request));
        assert_eq!(
            creations.begin(&phone, Step::CheckingOut, now, key),
            Err(Refused::Busy)
        );
        assert!(
            creations
                .status(&DeviceId("other".into()), &id, now)
                .is_none()
        );
        creations.end(&id, Ok(created()), now);
        assert_eq!(
            creations.status(&phone, &id, now).unwrap().created,
            Some(created())
        );
        assert_eq!(
            creations.begin(&phone, Step::CheckingOut, now, key),
            Err(Refused::Busy)
        );
        task.repository = "luma/../atlas".into();
        assert!(task.validate(Some("#42")).is_err());
    }

    #[test]
    fn only_the_device_that_asked_sees_a_creation() {
        let creations = Creations::default();
        let now = Instant::now();
        let id = creations
            .begin(&DeviceId("phone".into()), Step::Opening, now, None)
            .unwrap();
        assert_eq!(creations.status(&DeviceId("other".into()), &id, now), None);
    }

    #[test]
    fn a_device_runs_a_few_at_once_and_ended_ones_expire() {
        let creations = Creations::default();
        let phone = DeviceId("phone".into());
        let now = Instant::now();
        let ids: Vec<String> = (0..RUNNING_PER_DEVICE)
            .map(|_| creations.begin(&phone, Step::Opening, now, None).unwrap())
            .collect();
        assert_eq!(
            creations.begin(&phone, Step::Opening, now, None),
            Err(Refused::Busy)
        );
        // Another device is not held back by this one.
        assert!(
            creations
                .begin(&DeviceId("other".into()), Step::Opening, now, None)
                .is_ok()
        );
        creations.end(&ids[0], Err("no".into()), now);
        let id = creations.begin(&phone, Step::Opening, now, None).unwrap();
        assert_eq!(
            creations
                .status(&phone, &ids[0], now)
                .unwrap()
                .error
                .as_deref(),
            Some("no")
        );
        // Long after it ended, the next creation forgets it.
        let late = now + KEEP_ENDED;
        creations.end(&id, Err("no".into()), now);
        creations.begin(&phone, Step::Opening, late, None).unwrap();
        assert_eq!(creations.status(&phone, &ids[0], late), None);
    }
}
