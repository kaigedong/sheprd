//! The desktop's browser tabs on this computer, for phones to list in
//! their workspaces and open through the daemon: a local file's folder, a
//! page on this computer's loopback, or any other web page.
use super::*;
use crate::{
    SheprdWindow,
    browser::{Location, Store, Tab},
};
use gpui::Context;
use sheprd_remote_control::control::browser_tabs::{
    BrowserTab, MAX_BROWSER_TABS, MAX_THEME_BYTES, TabPage,
};

impl SheprdWindow {
    pub(crate) fn publish_remote_browser_tabs(&self, cx: &mut Context<Self>) {
        let Some(supervisor) = cx.try_global::<Supervisor>() else {
            return;
        };
        if !supervisor.config.enabled {
            return;
        }
        // Fenced by the boot the daemon shows phones, as pull requests are.
        let Health::Running(status) = &supervisor.health else {
            return;
        };
        let boot_id = status.boot_id.clone();
        let Some(endpoint) = self.endpoints.first() else {
            return;
        };
        let scope = crate::browser::scope(endpoint);
        let Some(store) = cx.try_global::<Store>() else {
            return;
        };
        let tabs: Vec<BrowserTab> = store
            .in_scope(&scope)
            .filter_map(browser_tab)
            .take(MAX_BROWSER_TABS)
            .collect();
        let theme_css = Some(crate::browser::kit_theme(&self.theme))
            .filter(|css| css.len() <= MAX_THEME_BYTES)
            .unwrap_or_default();
        let update = BrowserTabs {
            live: cfg!(target_os = "macos"),
            boot_id,
            tabs,
            theme_css,
        };
        if !update.valid() {
            return;
        }
        let supervisor = cx.global_mut::<Supervisor>();
        if supervisor.browser_tabs.as_deref() != Some(&update) {
            supervisor.browser_tabs = Some(Arc::new(update));
            supervisor.poke = true;
        }
    }
}

/// A tab as a phone opens it: a page, never an editor's own server or a
/// view the app draws.
pub(super) fn browser_tab(tab: &Tab) -> Option<BrowserTab> {
    if tab.place.is_editor() {
        return None;
    }
    let page = match tab.location.as_ref()? {
        Location::Web { url } => TabPage::Web {
            url: url.as_str().to_owned(),
        },
        // Phone file tabs do not carry the desktop's offline policy.
        Location::Local { file } if !file.offline() => {
            let (root, entry) = file.served();
            TabPage::File {
                root: root.to_str()?.to_owned(),
                entry: entry.to_owned(),
            }
        }
        _ => return None,
    };
    let tab = BrowserTab {
        id: tab.id.number(),
        workspace_id: tab.workspace_id.clone(),
        title: tab.title.clone(),
        page,
    };
    tab.valid().then_some(tab)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
