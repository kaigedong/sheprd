//! The Herdr desktop app's spaces and tabs (`sheprd_session::herdr_app`),
//! shown beside the workspaces the app keeps. That app owns them, so the
//! store holds them only while the app runs: they are never saved, never
//! written to the core's shared document, and every read of Herdr's
//! document replaces them. Closing one here hides it until Herdr drops it,
//! and leaves its terminals running.

use super::{Location, MAX_TABS, Place, Scope, Store, Tab, TabId, Zoom, clean_title, kept};
use crate::core_terminals::panes::Panes;
use sheprd_session::SavedWorkspace;
use std::collections::BTreeSet;

/// How the ids of Herdr's spaces and tabs start in the store, apart from
/// every id the app gives.
const PREFIX: &str = "herdr-app:";
/// How the ids of projected Rex sessions and windows start in the store.
const REX_PREFIX: &str = "rex-session:";
/// How the ids of a local T3 Code server's projects and threads start in
/// the store.
const T3_PREFIX: &str = "t3:";

/// Whether `id`, a workspace's or a tab's document id, belongs to an
/// externally owned mirrored space (Herdr desktop app, Rex server, or T3
/// Code server).
pub(crate) fn is_herdr_app(id: &str) -> bool {
    id.starts_with(PREFIX) || id.starts_with(REX_PREFIX) || is_t3(id)
}

/// Whether `id`, a workspace's or a tab's store id, is a T3 Code project's
/// or thread's.
pub(crate) fn is_t3(id: &str) -> bool {
    id.starts_with(T3_PREFIX)
}

/// The store's id for T3 Code's project or thread `id` on the server whose
/// environment is `environment`.
pub(crate) fn t3_id(environment: &str, id: &str) -> String {
    format!("{T3_PREFIX}{environment}:{id}")
}

/// The store's id for Herdr's space or tab `id`.
pub(crate) fn herdr_app_id(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// The store's id for a projected Rex session or window `id`.
#[cfg(feature = "rex")]
pub(crate) fn rex_space_id(id: &str) -> String {
    format!("{REX_PREFIX}{id}")
}

/// What one read of Herdr's document lists for a core.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct HerdrSpaces {
    /// This computer's spaces, each with the tabs shown here.
    pub(crate) spaces: Vec<HerdrSpace>,
    /// The store id of every space and tab of this computer's the document
    /// lists, shown or not: one closed here stays hidden while it is here.
    pub(crate) listed: BTreeSet<String>,
}

/// One of Herdr's spaces as the store shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HerdrSpace {
    /// The store's id, from [`herdr_app_id`].
    pub(crate) id: String,
    pub(crate) label: String,
    /// Whether the user named it in Herdr; otherwise it is named for its
    /// folder.
    pub(crate) custom: bool,
    pub(crate) cwd: String,
    pub(crate) tabs: Vec<HerdrTab>,
}

/// One of Herdr's tabs, holding the terminals no tab of the app holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HerdrTab {
    /// The store's id, from [`herdr_app_id`].
    pub(crate) id: String,
    pub(crate) name: Option<String>,
    pub(crate) panes: Panes,
}

impl Tab {
    /// Whether this is one of Herdr's tabs.
    pub(crate) fn is_herdr_app(&self) -> bool {
        self.space.as_deref().is_some_and(is_herdr_app)
    }
}

impl Store {
    /// Takes `spaces`, what Herdr's document now lists for `scope`, in place
    /// of what it listed before: its spaces after the workspaces the app
    /// keeps there, in its order, each with its tabs. A tab that stays keeps
    /// its id and the pane in use; one that goes is
    /// [dropped](Self::dropped_shared), so no window ends its terminals.
    /// Whether anything changed.
    pub(crate) fn mirror_herdr_app(&mut self, scope: &Scope, herdr: &HerdrSpaces) -> bool {
        self.mirror_external(scope, PREFIX, herdr)
    }

    /// Mirrors a Rex server's projected sessions and windows for `scope`,
    /// independently of Herdr's desktop spaces (`herdr-app:`). Non-persisted
    /// and non-destructive: closing a mirrored tab hides it without killing
    /// Rex blocks.
    #[cfg(feature = "rex")]
    pub(crate) fn mirror_rex(&mut self, scope: &Scope, rex: &HerdrSpaces) -> bool {
        self.mirror_external(scope, REX_PREFIX, rex)
    }

    /// Mirrors a local T3 Code server's projects, each with a tab for every
    /// thread opened as a chat. Never saved; closing one hides it and leaves
    /// its chat running.
    pub(crate) fn mirror_t3(&mut self, scope: &Scope, t3: &HerdrSpaces) -> bool {
        self.mirror_external(scope, T3_PREFIX, t3)
    }

    fn mirror_external(&mut self, scope: &Scope, prefix: &str, external: &HerdrSpaces) -> bool {
        let HerdrSpaces { spaces, listed } = external;
        // Hidden here until the external source drops it, even while a tab of
        // the app holds its terminals.
        self.herdr_hidden.retain(|(hidden, id)| {
            hidden != scope || !id.starts_with(prefix) || listed.contains(id)
        });
        let hidden = |id: &str| self.herdr_hidden.contains(&(scope.clone(), id.to_owned()));
        let shown: Vec<&HerdrSpace> = (spaces.iter()).filter(|space| !hidden(&space.id)).collect();
        let before = (self.workspaces.clone(), self.tabs.clone());
        let ours = |workspace: &SavedWorkspace| {
            workspace.scope == scope.as_str() && workspace.id.starts_with(prefix)
        };
        self.workspaces.retain(|workspace| !ours(workspace));
        let at = (self.workspaces.iter())
            .rposition(|workspace| workspace.scope == scope.as_str())
            .map_or(self.workspaces.len(), |last| last + 1);
        let workspaces: Vec<SavedWorkspace> = (shown.iter())
            .map(|space| SavedWorkspace {
                cwd: space.cwd.clone(),
                custom: space.custom,
                id: space.id.clone(),
                label: kept::clean_label(&space.label),
                scope: scope.as_str().to_owned(),
            })
            .filter(SavedWorkspace::valid)
            .collect();
        self.workspaces.splice(at..at, workspaces);
        let mut held: Vec<Tab> = Vec::new();
        self.tabs.retain(|tab| {
            if &tab.scope != scope || !tab.space.as_deref().is_some_and(|s| s.starts_with(prefix)) {
                return true;
            }
            held.push(tab.clone());
            false
        });
        for space in &shown {
            if self.kept_workspace(scope, &space.id).is_none() {
                continue;
            }
            for herdr in space.tabs.iter().filter(|tab| !hidden(&tab.id)) {
                let found = held
                    .iter()
                    .position(|tab| tab.space.as_deref() == Some(herdr.id.as_str()));
                let tab = match found {
                    Some(index) => {
                        let mut tab = held.remove(index);
                        // The pane in use and the zoomed one stay while
                        // the tab holds them.
                        let (active, zoomed) = match &tab.location {
                            Some(Location::CoreTerminal { active, zoomed, .. }) => {
                                let still = |terminal: &Option<sheprd_backend::TerminalId>| {
                                    terminal
                                        .clone()
                                        .filter(|terminal| herdr.panes.contains(terminal))
                                };
                                (still(active), still(zoomed))
                            }
                            _ => (None, None),
                        };
                        tab.location = Some(location(herdr, active, zoomed));
                        tab.workspace_id.clone_from(&space.id);
                        tab
                    }
                    None if self.tabs.len() < MAX_TABS => {
                        let location = location(herdr, None, None);
                        let id = TabId(self.next);
                        self.next += 1;
                        Tab {
                            id,
                            scope: scope.clone(),
                            workspace_id: space.id.clone(),
                            title: location.default_title(),
                            location: Some(location),
                            origin: None,
                            place: Place::Group,
                            space: Some(herdr.id.clone()),
                            zoom: Zoom::default(),
                        }
                    }
                    None => {
                        tracing::warn!("No room for a Herdr desktop tab");
                        continue;
                    }
                };
                self.tabs.push(tab);
            }
        }
        for tab in held {
            self.remember_dropped(tab.id);
        }
        before != (self.workspaces.clone(), self.tabs.clone())
    }

    /// Hides Herdr's space or tab `id` here until Herdr drops it, and its
    /// tabs `gone` with it are dropped, so no window ends their terminals.
    pub(super) fn hide_herdr_app<'a>(
        &mut self,
        scope: &Scope,
        id: &str,
        gone: impl IntoIterator<Item = &'a Tab>,
    ) {
        if !is_herdr_app(id) {
            return;
        }
        self.herdr_hidden.insert((scope.clone(), id.to_owned()));
        for tab in gone.into_iter().filter(|tab| tab.is_herdr_app()) {
            self.remember_dropped(tab.id);
        }
    }

    /// Shows the external tab or space `id` again after the user closed it
    /// here; the next mirror holds it. Whether it was hidden.
    pub(crate) fn reveal_external(&mut self, scope: &Scope, id: &str) -> bool {
        self.herdr_hidden.remove(&(scope.clone(), id.to_owned()))
    }

    /// Where `scope`'s next own workspace goes: before Herdr's spaces,
    /// which follow the workspaces the app keeps.
    pub(super) fn own_workspace_slot(&self, scope: &Scope) -> usize {
        (self.workspaces.iter())
            .position(|workspace| workspace.scope == scope.as_str() && is_herdr_app(&workspace.id))
            .unwrap_or(self.workspaces.len())
    }
}

fn location(
    tab: &HerdrTab,
    active: Option<sheprd_backend::TerminalId>,
    zoomed: Option<sheprd_backend::TerminalId>,
) -> Location {
    Location::CoreTerminal {
        panes: tab.panes.clone(),
        observe: false,
        active,
        zoomed,
        name: (tab.name.as_deref().map(clean_title)).filter(|name| !name.is_empty()),
        names: Default::default(),
    }
}
