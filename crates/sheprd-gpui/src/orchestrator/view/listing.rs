//! What the list shows, across every repository: the repositories asked
//! for, each one's rows by the search, filters, and sort, then one list of
//! all of them narrowed by the backend and project pills and grouped.

use super::{
    OrchestratorView, RepoSpec,
    repo::Repo,
    rows::{self, ItemRow, Runs, Tab},
};
use crate::orchestrator::{Item, Provider, Snapshot, Stores};
use gpui::Context;
use std::{collections::HashSet, sync::Arc};

impl OrchestratorView {
    /// The repositories the header, pills, and banners name: every one
    /// asked for but folders outside Git, and each repository once.
    pub(super) fn projects_named(&self) -> impl Iterator<Item = &Repo> {
        self.repos
            .iter()
            .filter(|repo| !repo.outside_git() && std::ptr::eq(self.project_of(repo), *repo))
    }

    /// The checkout standing for `repo`'s project: the first on its host
    /// whose worker found the same repository. A herdr-core workspace whose
    /// Git common directory was not read in time is keyed by its folder, so
    /// several folders of one repository can each be a checkout here.
    pub(super) fn project_of<'a>(&'a self, repo: &'a Repo) -> &'a Repo {
        let Some(info) = repo
            .snapshot
            .repo
            .as_ref()
            .filter(|_| repo.remote.is_none())
        else {
            return repo;
        };
        self.repos
            .iter()
            .find(|other| {
                other.remote.is_none()
                    && other.request.target == repo.request.target
                    && other
                        .snapshot
                        .repo
                        .as_ref()
                        .is_some_and(|found| found.repository == info.repository)
            })
            .unwrap_or(repo)
    }

    /// The projects the shown list could hold: for Tasks, those with Beads.
    pub(super) fn projects_listing(&self) -> impl Iterator<Item = &Repo> {
        let tasks = self.tab == Tab::Tasks;
        self.projects_named()
            .filter(move |repo| !tasks || repo.has_beads())
    }

    /// Whether any project offers tasks, so the bar lists the section.
    pub(crate) fn has_tasks(&self) -> bool {
        self.repos.iter().any(Repo::has_beads)
    }

    /// Tells every repository's worker whether the view is on screen; a
    /// hidden one syncs less often. Cheap, so the tick calls it each time.
    pub(crate) fn set_visible(&self, visible: bool) {
        for service in self.repos.iter().filter_map(|repo| repo.service.as_ref()) {
            service.set_visible(visible);
        }
    }

    /// Lists the projects in `specs`: a repository no longer asked for stops
    /// its worker, a new candidate starts its own. The active one stays active.
    /// Repositories read without a checkout follow the checkouts, kept.
    pub(crate) fn set_repos(&mut self, mut specs: Vec<RepoSpec>, cx: &mut Context<Self>) {
        self.skipped_repos
            .retain(|key| specs.iter().any(|spec| spec.key == *key));
        specs.retain(|spec| !self.skipped_repos.contains(&spec.key));
        self.adopt_stores(&specs);
        // Keep each repository's live workspace id current: a repo first seen
        // through a Herdr 2 space or a workspace closed since moves onto the
        // live Herdr 1 workspace as soon as one is available.
        for repo in self.repos.iter_mut().filter(|repo| repo.remote.is_none()) {
            if let Some(spec) = specs.iter().find(|spec| spec.key == repo.key) {
                repo.request
                    .workspace_id
                    .clone_from(&spec.request.workspace_id);
                repo.host.clone_from(&spec.host);
            }
        }
        let checkouts = self.repos.iter().filter(|repo| repo.remote.is_none());
        let same = specs.len() == checkouts.clone().count()
            && specs
                .iter()
                .zip(checkouts)
                .all(|(spec, repo)| spec.key == repo.key);
        if same {
            return;
        }
        let active = self.repo().map(|repo| repo.key.clone());
        let (remote, mut kept): (Vec<Repo>, Vec<Repo>) = std::mem::take(&mut self.repos)
            .into_iter()
            .partition(|repo| repo.remote.is_some());
        self.repos = specs
            .into_iter()
            .map(
                |spec| match kept.iter().position(|repo| repo.key == spec.key) {
                    Some(index) => kept.swap_remove(index),
                    None => Repo::start(spec),
                },
            )
            .chain(remote)
            .collect();
        self.active = active
            .and_then(|key| self.repos.iter().position(|repo| repo.key == key))
            .unwrap_or(0);
        // An Azure DevOps project stays picked while any repository lists it.
        self.projects.retain(|key| {
            super::projects::is_azure_project(key) || self.repos.iter().any(|repo| repo.key == *key)
        });
        self.refresh_rows();
        cx.notify();
    }

    /// Tells the workers kept across `set_repos` where pasted tokens are saved
    /// now, or the account page and they would use different stores after
    /// `allow_plaintext_credentials` changes. A full queue leaves the old
    /// stores here, so the next tick asks again.
    fn adopt_stores(&mut self, specs: &[RepoSpec]) {
        // A repository read without a checkout reads as the checkouts do.
        let shared = specs.first().map(|spec| spec.request.stores());
        for repo in &mut self.repos {
            let spec = specs.iter().find(|spec| spec.key == repo.key);
            let Some(stores) = spec
                .map(|spec| spec.request.stores())
                .or(shared.filter(|_| repo.remote.is_some()))
            else {
                continue;
            };
            if stores != repo.request.stores()
                && repo
                    .service
                    .as_ref()
                    .is_none_or(|service| service.set_stores(stores))
            {
                repo.request.set_stores(stores);
            }
        }
    }

    /// Where the checkouts listed read saved tokens from, which a
    /// repository read without one follows.
    pub(super) fn stores(&self) -> Stores {
        self.repos
            .iter()
            .find(|repo| repo.remote.is_none())
            .map(|repo| repo.request.stores())
            .unwrap_or_default()
    }

    /// Keep ordinary folders out of the project list without restarting a
    /// failed discovery on every window tick. Other failures remain visible.
    pub(super) fn discard_non_projects(&mut self) {
        let active = self.repo().map(|repo| repo.key.clone());
        self.repos.retain(|repo| {
            if matches!(
                repo.snapshot.error.as_deref(),
                Some(crate::orchestrator::Error::NotARepository)
            ) {
                self.skipped_repos.insert(repo.key.clone());
                false
            } else {
                true
            }
        });
        self.active = active
            .and_then(|key| self.repos.iter().position(|repo| repo.key == key))
            .unwrap_or(0);
        self.projects
            .retain(|key| !self.skipped_repos.contains(key));
    }

    /// Lists only the project `key` names, as a menu opening one workspace's
    /// issues asks, and makes checkout `key` the active repository: a run
    /// the caller then restarts or adopts is looked up, and acted on, there
    /// rather than in whichever project was active before. Anything still
    /// waiting on the old project's answer is closed rather than rebound.
    pub(crate) fn only_project(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(pick) = self.pick_of(&key) else {
            return;
        };
        if let Some(repo) = self.repos.iter().position(|repo| repo.key == key)
            && repo != self.active
        {
            // A dialog or confirmation still open shows the old project's
            // choices; submitting it would act through the new one.
            self.dialog = None;
            self.confirm = None;
            self.active = repo;
        }
        self.projects = HashSet::from([pick]);
        self.refresh_rows();
        cx.notify();
    }

    /// The item a row shows.
    pub(super) fn row_item(&self, row: &ItemRow) -> &Item {
        &self.repos[row.repo].snapshot.items[row.item]
    }

    /// The repository listing `key`: the one its row in the shown list
    /// came from, so a page and its actions go to the checkout the row is,
    /// else the first holding it.
    pub(super) fn repo_of(&self, key: &str) -> Option<usize> {
        self.lines
            .iter()
            .find_map(|line| match line {
                rows::Line::Row(row) if self.row_item(row).key.canonical() == key => Some(row.repo),
                _ => None,
            })
            .or_else(|| self.repos.iter().position(|repo| repo.item(key).is_some()))
    }

    /// The repositories listing the item `key`, beyond the one its row shows.
    pub(super) fn twins(&self, key: &str) -> usize {
        self.holders
            .get(key)
            .map_or(0, |repos| repos.len().saturating_sub(1))
    }

    /// Makes the repository listing `key` the active one, so its page and
    /// actions go to it.
    pub(super) fn activate(&mut self, key: &str) {
        if let Some(repo) = self.repo_of(key) {
            self.active = repo;
        }
    }

    pub(super) fn refresh_rows(&mut self) {
        // A folder outside Git has no pill (`projects_named`), so a pick of
        // it, as opening its workspace's issues makes, could not be undone.
        let repos = &self.repos;
        self.projects.retain(|key| {
            !repos
                .iter()
                .any(|repo| repo.key == *key && repo.outside_git())
        });
        // A checkout picked before its worker found its repository may now
        // stand behind another checkout of it (`project_of`).
        let picks = std::mem::take(&mut self.projects);
        self.projects = picks
            .into_iter()
            .map(|key| self.pick_of(&key).unwrap_or(key))
            .collect();
        let open = self.detail.as_ref().map(|detail| &detail.key);
        if self.revealed.as_ref() != open {
            self.revealed = None;
        }
        // Owned, so the scopes can be applied while it is in hand.
        let revealed = self.revealed.clone();
        let revealed = revealed.as_deref();
        for (index, repo) in self.repos.iter_mut().enumerate() {
            let found = crate::orchestrator::naming::found_runs(
                &repo.snapshot.items,
                &repo.recorded_runs,
                &self.live_branches,
                &repo.snapshot.branches,
                &self.live,
            );
            repo.snapshot.runs = if found.is_empty() {
                repo.recorded_runs.clone()
            } else {
                Arc::new(repo.recorded_runs.iter().cloned().chain(found).collect())
            };
            repo.stand_ins = stand_ins(&repo.snapshot);
            repo.review_request = repo.reading_login().and_then(|login| {
                repo.snapshot.items.iter().position(|item| {
                    item.state == "open"
                        && rows::status_of(item, &repo.snapshot.pr_status)
                            .is_some_and(|status| status.requests(login))
                })
            });
            let items = &repo.snapshot.items;
            let runs = Runs::new(&repo.snapshot.runs, &repo.snapshot.sessions, &self.live);
            let mut issues = rows::issue_rows(
                items,
                &runs,
                &self.query,
                self.filters,
                self.sort,
                &self.collapsed,
            );
            // Azure DevOps names two people alike as easily as not: its
            // Mine matches by the identity id the worker read, not by name.
            let by_identity = repo.reads_azure();
            let mut pulls = rows::pull_request_rows(
                items,
                &runs,
                &self.query,
                self.filters,
                (repo.reading_login(), &repo.snapshot.pr_status),
                if by_identity {
                    rows::Yours::default()
                } else {
                    self.yours
                },
                self.sort,
            );
            if by_identity {
                let (login, statuses) = (repo.reading_login(), &repo.snapshot.pr_status);
                let authored = &repo.snapshot.authored;
                pulls.retain(|row| {
                    let item = &items[row.item];
                    let opened = authored.contains(&item.key.canonical());
                    self.yours
                        .holds(opened, rows::status_of(item, statuses), login)
                });
            }
            if let Some(key) = revealed
                && let Some(at) = items
                    .iter()
                    .position(|item| item.pull_request.is_some() && item.key.canonical() == key)
                && !pulls.iter().any(|row| row.item == at)
            {
                pulls.push(ItemRow {
                    repo: 0,
                    item: at,
                    depth: 0,
                    children: None,
                    run: runs.latest().get(key).copied(),
                });
            }
            let mut tasks = if self.tab == Tab::Tasks {
                rows::task_rows(
                    items,
                    &runs,
                    &self.query,
                    self.filters,
                    self.sort,
                    &self.collapsed,
                    &self.task_filters,
                )
            } else {
                Vec::new()
            };
            let mut matched = if self.tab == Tab::Issues {
                rows::issue_matches(items, &runs, &self.query, self.filters, self.sort)
            } else {
                Vec::new()
            };
            if let Some(label) = &self.label {
                for rows in [&mut issues, &mut tasks, &mut matched] {
                    rows.retain(|row| items[row.item].labels.iter().any(|has| has == label));
                    // A child kept without its parent stands on its own.
                    for row in rows {
                        row.depth = 0;
                        row.children = None;
                    }
                }
            }
            if let Some(key) = revealed {
                let ensure = |list: &mut Vec<ItemRow>, matches: fn(&Item) -> bool| {
                    if let Some(at) = items
                        .iter()
                        .position(|item| matches(item) && item.key.canonical() == key)
                        && !list.iter().any(|row| row.item == at)
                    {
                        list.push(ItemRow {
                            repo: 0,
                            item: at,
                            depth: 0,
                            children: None,
                            run: runs.latest().get(key).copied(),
                        });
                    }
                };
                match self.tab {
                    Tab::PullRequests => {}
                    Tab::Issues => ensure(&mut issues, |item| item.pull_request.is_none()),
                    Tab::Tasks => ensure(&mut tasks, |item| {
                        item.pull_request.is_none() && item.key.source.provider == Provider::Beads
                    }),
                }
            }
            for row in issues
                .iter_mut()
                .chain(&mut pulls)
                .chain(&mut tasks)
                .chain(&mut matched)
            {
                row.repo = index;
            }
            repo.issue_matches = matched;
            repo.issue_rows = issues;
            repo.pull_request_rows = pulls;
            repo.task_rows = tasks;
        }
        if self.tab == Tab::Issues {
            self.apply_scope(revealed);
        }
        // The backends and projects picked narrow what every repository
        // lists, then all of it is one list.

        let backend = |row: &ItemRow| {
            self.tab == Tab::Tasks
                || self.backends.is_empty()
                || self
                    .backends
                    .contains(&self.row_item(row).key.source.provider)
        };
        let mut lists: Vec<Vec<ItemRow>> = self
            .repos
            .iter()
            .map(|repo| {
                let rows = match self.tab {
                    Tab::Issues => &repo.issue_rows,
                    Tab::PullRequests => &repo.pull_request_rows,
                    Tab::Tasks => &repo.task_rows,
                };
                // A child whose parent's backend is filtered out goes with it.
                let mut kept = Vec::new();
                let mut parent_kept = false;
                for row in rows {
                    if row.depth == 0 {
                        // Projects narrow by the item's own project on
                        // Azure DevOps, whoever listed it.
                        parent_kept = backend(row) && self.picked(repo, self.row_item(row));
                    }
                    if parent_kept {
                        kept.push(*row);
                    }
                }
                kept
            })
            .collect();
        // The revealed item, when the pills hide it from every checkout, comes
        // from the first listing it. One a picked checkout lists stays that
        // checkout's row, which its open page reads.
        let is_revealed =
            |row: &ItemRow| revealed == Some(self.row_item(row).key.canonical().as_str());
        if revealed.is_some()
            && !lists.iter().flatten().any(is_revealed)
            && let Some(row) = self
                .repos
                .iter()
                .flat_map(|repo| match self.tab {
                    Tab::Issues => &repo.issue_rows,
                    Tab::PullRequests => &repo.pull_request_rows,
                    Tab::Tasks => &repo.task_rows,
                })
                .find(|row| is_revealed(row))
            && let Some(list) = lists.get_mut(row.repo)
        {
            list.push(*row);
        }
        let merged = rows::merge(lists, |row| self.row_item(row), self.sort);
        let (merged, holders) = rows::dedupe(merged, |row| self.row_item(row).key.canonical());
        self.holders = holders;
        let lines = match self.tab {
            Tab::Issues | Tab::Tasks => rows::issue_lines(&merged, |row| self.row_item(row)),
            Tab::PullRequests => rows::pull_request_lines(&merged, |row| {
                let repo = &self.repos[row.repo];
                let item = self.row_item(row);
                let status = rows::status_of(item, &repo.snapshot.pr_status);
                let login = repo.reading_login();
                match repo.opened_by_identity(item) {
                    Some(mine) => rows::Next::given(mine, item, status, login),
                    None => rows::Next::of(item, status, login),
                }
            }),
        };
        let mut providers: Vec<Provider> = Vec::new();
        let mut number_chars = 0;
        for line in &lines {
            if let rows::Line::Row(row) = line {
                let item = self.row_item(row);
                let provider = item.key.source.provider;
                if !providers.contains(&provider) {
                    providers.push(provider);
                }
                number_chars = number_chars.max(item.identifier.chars().count());
            }
        }
        self.mixed_sources = providers.len() > 1;
        self.number_chars = number_chars;
        self.lines = lines;
        self.revision += 1;
        // A pill picked since may show the revealed item from another
        // checkout: its open page follows its row, and reloads a pull request
        // there.
        if let Some(key) = self.revealed.clone() {
            let before = self.active;
            self.activate(&key);
            if self.active != before && self.tab == Tab::PullRequests {
                self.reload_pull_request();
                self.follow_pull_request();
            }
        }
        if self.selected.is_none() || !self.selection_listed() {
            self.selected = self.keys().into_iter().next();
        }
    }

    /// The selectable keys of the shown list, in order.
    pub(super) fn keys(&self) -> Vec<String> {
        self.lines
            .iter()
            .filter_map(|line| match line {
                rows::Line::Row(row) => Some(self.row_item(row).key.canonical()),
                rows::Line::Heading { .. } => None,
            })
            .collect()
    }

    pub(super) fn selection_listed(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|selected| self.keys().contains(selected))
    }

    /// The item `key` names, or the stand-in of one a run works on that is
    /// no longer listed.
    pub(super) fn item(&self, key: &str) -> Option<&Item> {
        // The copy of the checkout the row shows: another checkout may have
        // read the item differently.
        self.repo_of(key)
            .and_then(|repo| self.repos[repo].item(key))
            .or_else(|| self.repos.iter().find_map(|repo| repo.item(key)))
    }

    /// Every repository's items and runs, those found from branches
    /// included, with the host it is on, for the bar's counts and the
    /// Overview.
    pub(crate) fn listed(
        &self,
    ) -> impl Iterator<
        Item = (
            &sheprd_client::ConnectTarget,
            &[Item],
            &[crate::orchestrator::Run],
        ),
    > {
        self.repos.iter().map(|repo| {
            (
                &repo.request.target,
                repo.snapshot.items.as_slice(),
                repo.snapshot.runs.as_slice(),
            )
        })
    }

    /// The list line showing `key`, counting the headings.
    pub(super) fn line_of(&self, key: &str) -> usize {
        self.lines
            .iter()
            .position(|line| {
                matches!(line, rows::Line::Row(row) if self.row_item(row).key.canonical() == key)
            })
            .unwrap_or(0)
    }

    /// Automation context and drag label for the orchestrator item `key`.
    pub(crate) fn item_automation_context(
        &self,
        key: &str,
    ) -> Option<(
        crate::automations::Machine,
        crate::automations::ContextItem,
        String,
    )> {
        let repo_idx = self.repo_of(key)?;
        let repo = self.repos.get(repo_idx)?;
        let machine = crate::automations::Machine::of(&repo.request.target)?;
        let item = self.item(key)?;
        let repo_path = (!repo.request.checkout.is_empty()).then(|| repo.request.checkout.clone());
        if let Some(pr) = &item.pull_request {
            let label = format!("PR #{} · {}", pr.number, item.title);
            return Some((
                machine,
                crate::automations::ContextItem::Pr {
                    repo: item.key.source.repository.clone(),
                    number: pr.number,
                    space_id: (!repo.request.workspace_id.is_empty())
                        .then(|| repo.request.workspace_id.clone()),
                    space_path: repo_path,
                    pane: None,
                },
                label,
            ));
        }
        if let Ok(number) = item.key.native_id.parse::<u64>() {
            let label = format!("#{} · {}", number, item.title);
            return Some((
                machine,
                crate::automations::ContextItem::Issue {
                    repo: item.key.source.repository.clone(),
                    number,
                    repo_path,
                },
                label,
            ));
        }
        repo_path.map(|path| {
            (
                machine,
                crate::automations::ContextItem::Repo {
                    path,
                    name: item.key.source.repository.clone(),
                },
                item.title.clone(),
            )
        })
    }

    /// Automation context for the currently open or selected orchestrator item.
    pub(crate) fn active_automation_item(
        &self,
    ) -> Option<(crate::automations::Machine, crate::automations::ContextItem)> {
        let key = self
            .detail
            .as_ref()
            .map(|detail| detail.key.as_str())
            .or(self.selected.as_deref())?;
        let (machine, item, _) = self.item_automation_context(key)?;
        Some((machine, item))
    }
}

/// A stand-in for each item a run works on that the snapshot no longer lists.
fn stand_ins(snapshot: &Snapshot) -> Vec<Item> {
    let listed: HashSet<String> = snapshot
        .items
        .iter()
        .map(|item| item.key.canonical())
        .collect();
    let mut keys: Vec<&str> = snapshot
        .runs
        .iter()
        .map(|run| run.item_key.as_str())
        .filter(|key| !listed.contains(*key))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter()
        .filter_map(|key| key.parse().ok())
        .map(Item::stand_in)
        .collect()
}
