//! The sidebar: spaces and agents, the rows that show them, and the hover
//! menu a resting pointer opens.
// i18n: migrated

mod accessibility;
mod activity;
mod agents;
mod animated;
pub(crate) mod antigravity;
mod cell;
pub(crate) mod cull;
mod device_drag;
mod front_watch;
mod host_drop;
mod host_row;
pub(crate) mod hosted;
mod hover;
mod layout;
mod layouts;
pub(crate) mod merged_hosts;
mod metrics;
mod monitors;
mod note_line;
mod older;
mod order;
mod origin_line;
pub(crate) mod progress;
mod rail;
mod render;
mod reorder;
mod repository;
mod row;
mod search;
#[cfg(test)]
pub(crate) use search::Pull as SpacePull;
pub(crate) use search::Pulls as SpacePulls;
pub(crate) mod slide;
mod space_selection;
mod sticky;
mod tab_reorder;
mod tag_groups;
mod tokens;
mod update_pill;
mod view;
mod wash;
mod workspaces;

#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "integration-test"))]
pub(crate) mod layout_tests;

#[cfg(all(feature = "integration-test", target_os = "macos"))]
pub(crate) mod native_tests;

pub(crate) use {
    activity::{
        Activity, ActivityPanel, BAR_WIDTH, BUTTON as BAR_BUTTON, ICON as BAR_ICON,
        icon as activity_icon, label as activity_label,
    },
    agents::{
        ChatMark, Indicators, agent_icon, agent_name, pane_name, state_label, status_indicator,
        status_text,
    },
    device_drag::DeviceDrag,
    host_drop::{DropRowKey, HostDrops},
    hover::{HoverMenu, HoverRest},
    metrics::{ARROW_RESERVE, HOST_ARROW_WIDTH, HOST_GAP, ICON_RESERVE, LABEL_GAP, STATUS_WIDTH},
    rail::SidebarMode,
    render::NestedReveal,
    reorder::WorkspaceDrag,
    row::{compact, github_mark, label_text, styled as styled_token},
    search::SidebarSearch,
    tab_reorder::NestedTabReorder,
    view::SidebarView,
    workspaces::{label_of, workspace_entries, workspace_label},
};

pub(crate) use front_watch::FrontWatch;
pub(crate) use layout::SidebarMetrics;
pub(crate) use order::step as sidebar_step;
pub(crate) use space_selection::SpaceSelection;

#[cfg(any(test, feature = "integration-test"))]
pub(crate) use metrics::LABEL_WIDTH;

#[cfg(test)]
pub(crate) use repository::initials as repository_initials;

pub(crate) use view::cached as cached_view;

use agents::agents_sort;
pub(crate) use agents::listed::{CoreAgent, CoreAgents, Listed, Target as AgentTarget};
use metrics::*;
use row::{RowBadge, first_text};
use workspaces::visible_workspace_entries;

pub(crate) const DEVICE_FOOTER_HEIGHT: f32 = 40.;

#[derive(Clone, Copy)]
pub(crate) enum SidebarDrag {
    Width { start: f32, width: f32 },
    Split,
}
