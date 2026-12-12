//! `sheprd-automate install-sample ID [--repo PATH]`: copies a built-in
//! sample into a repository's automations folder, or, without `--repo`, into
//! the personal folder, where it runs on every registered repository. Either
//! way it waits for the person's approval before it runs.

use crate::{
    Error, Result,
    fingerprint::Fingerprint,
    paths::{Paths, private_dir},
    runner::now,
    scan,
    store::Store,
};
use sheprd_automation::{Limits, Plan, Source};
use std::path::{Path, PathBuf};

/// Installs sample `id`; the message to show and the script's path.
pub(super) fn install(
    paths: &Paths,
    store: &Store,
    id: &str,
    repo: Option<&Path>,
) -> Result<(String, PathBuf)> {
    let sample =
        sheprd_automation::samples::find(id).ok_or_else(|| Error::UnknownSample(id.to_owned()))?;
    let repo = match repo {
        Some(repo) => {
            let repo = std::fs::canonicalize(repo).map_err(Error::io(repo))?;
            if !repo.join(".git").exists() {
                return Err(Error::NotRepository(repo));
            }
            Some(repo)
        }
        None => None,
    };
    let dir = match &repo {
        Some(repo) => {
            let dir = crate::paths::repository_scripts(repo);
            std::fs::create_dir_all(&dir).map_err(Error::io(&dir))?;
            dir
        }
        None => {
            let dir = paths.personal();
            private_dir(&dir).map_err(Error::io(&dir))?;
            dir
        }
    };
    let dest = dir.join(sample.filename);
    if dest.exists() {
        return Err(Error::SampleExists(dest));
    }
    let source = Source::new(sample.filename.trim_end_matches(".luau"), sample.source);
    let plan = Plan::build(&source, Limits::default());
    if repo.is_none() && plan.as_ref().is_ok_and(Plan::uses_run) {
        return Err(Error::PersonalCannotRun);
    }
    std::fs::write(&dest, sample.source).map_err(Error::io(&dest))?;
    let now = now();
    if let Some(repo) = &repo {
        store.add_repo(&repo.to_string_lossy(), now)?;
    }
    let source = Source::read(&dest)?;
    let plan = Plan::build(&source, Limits::default());
    let fingerprint = plan
        .as_ref()
        .ok()
        .map(|plan| Fingerprint::of(&source, plan, repo.as_deref()));
    let canonical = std::fs::canonicalize(&dest).unwrap_or(dest);
    let path_text = canonical.to_string_lossy().into_owned();
    let row = scan::row(
        &source,
        plan.as_ref(),
        fingerprint.as_ref(),
        path_text.clone(),
        repo.as_deref(),
        now,
    );
    store.put_script(&row)?;
    let message = format!(
        "installed sample {} at {path_text}; review and approve it before it runs",
        sample.name
    );
    Ok((message, canonical))
}
