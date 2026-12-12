//! Plan usage in the status bar, its panel, and the Usage section. Reading
//! it is `herdr-usage`'s; this draws it, keeps the Keychain grants the user
//! gave, and embeds the provider logos.
// i18n: migrated

mod access;
pub(crate) mod activity;
pub(crate) mod credit;
mod details;
mod hosted;
mod icons;
pub(crate) mod ledger;
pub(crate) mod machines;
mod panel;
mod render;
mod section;
pub(crate) mod text;
mod ui;
pub(crate) mod you;

#[cfg(test)]
mod tests;

pub(crate) use access::KeychainGrants;
pub(crate) use icons::path as icon_path;
pub(crate) use panel::PANEL_WIDTH;
pub(crate) use render::{Hint, bar_figures};
pub(crate) use sheprd_usage::{
    Access, Fresh, Host, Provider, Reading, Shell, Usage, UsageConfig, model, registry, service,
};

pub(crate) fn icon(path: &str) -> Option<&'static [u8]> {
    icons::PROVIDER_ICONS
        .iter()
        .find(|(name, _)| *name == path)
        .map(|(_, bytes)| *bytes)
}

pub(crate) fn icon_paths() -> impl Iterator<Item = &'static str> {
    icons::PROVIDER_ICONS.iter().map(|(name, _)| *name)
}
