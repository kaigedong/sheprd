//! The `sheprd-acp` a phone's new chats run, and whether it lets them
//! switch to another installed agent later, as the desktop's chats do.

use super::{Error, Hub, Result, on_core};
use sheprd_chat_protocol::{Agent, find};
use sheprd_client::agent_choice::{self, AgentChoice};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::SystemTime,
};

/// The program a new chat runs, and the choice it offers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Launcher {
    pub(crate) program: PathBuf,
    pub(crate) continuation: Option<Continuation>,
    pub(crate) choice: AgentChoice,
    /// The file a finder's chat looks with.
    pub(crate) find: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Continuation {
    Resume(String),
    New(sheprd_chat_protocol::thread::ThreadId),
}

impl Launcher {
    /// The arguments after the program that start `agent`, as the program
    /// takes them; a line typed into a shell takes [`Self::words`].
    pub(crate) fn args(&self, agent: Agent) -> Vec<String> {
        self.choice
            .option()
            .map(str::to_owned)
            .into_iter()
            .chain(
                self.find
                    .iter()
                    .flat_map(|file| [find::FILE_OPTION.to_owned(), file.clone()]),
            )
            .chain(self.continuation.iter().flat_map(|mode| match mode {
                Continuation::Resume(session) => ["--resume".to_owned(), session.clone()],
                Continuation::New(id) => [
                    sheprd_chat_protocol::thread::continuation::OPTION.to_owned(),
                    id.to_string(),
                ],
            }))
            .chain([agent.to_string()])
            .collect()
    }

    /// [`Self::args`] for a line the pane's shell reads, each quoted by
    /// `quote` unless it is a plain word.
    pub(super) fn words(&self, agent: Agent, quote: impl Fn(&str) -> String) -> String {
        self.args(agent)
            .iter()
            .map(|arg| if plain(arg) { arg.clone() } else { quote(arg) })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The program and [`Self::args`].
    pub(crate) fn argv(&self, agent: Agent) -> Vec<String> {
        std::iter::once(self.program.to_string_lossy().into_owned())
            .chain(self.args(agent))
            .collect()
    }
}

/// The last program asked, by path and modification time, so a program
/// replaced in place (an update) is asked again and others are not.
#[derive(Debug, Default)]
pub(super) struct Asked(Mutex<Option<(PathBuf, Option<SystemTime>, AgentChoice)>>);

impl Asked {
    fn get(&self, program: &Path, modified: Option<SystemTime>) -> Option<AgentChoice> {
        let asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asked
            .as_ref()
            .filter(|(path, time, _)| path == program && *time == modified)
            .map(|(.., choice)| *choice)
    }

    fn set(&self, program: PathBuf, modified: Option<SystemTime>, choice: AgentChoice) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((program, modified, choice));
    }
}

impl Hub {
    /// The program new chats run, asked once whether it offers the choice.
    pub(super) async fn launcher(&self) -> Result<Launcher> {
        let program = self.program().ok_or(Error::ProgramMissing)?;
        let asked = &self.asked;
        let path = program.clone();
        let modified = on_core(move || Ok(modified(&path))).await?;
        if let Some(choice) = asked.get(&program, modified) {
            return Ok(Launcher {
                program,
                choice,
                find: None,
                continuation: None,
            });
        }
        let path = program.clone();
        let choice = on_core(move || Ok(AgentChoice::of(&path))).await?;
        asked.set(program.clone(), modified, choice);
        Ok(Launcher {
            program,
            choice,
            find: None,
            continuation: None,
        })
    }

    /// [`Self::launcher`] for a finder that looks with `file`; a program
    /// that predates finders would refuse it, so its chat goes without.
    pub(super) async fn finder(&self, file: Option<&Path>) -> Result<Launcher> {
        let mut launcher = self.launcher().await?;
        if let Some(file) = file.and_then(Path::to_str) {
            let program = launcher.program.clone();
            let offers = on_core(move || Ok(agent_choice::offers(&program, find::FILE_OPTION)));
            if offers.await? {
                launcher.find = Some(file.to_owned());
            }
        }
        Ok(launcher)
    }
}

/// Whether `word` needs no quoting in any shell a chat's line is typed into.
fn plain(word: &str) -> bool {
    word.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(c, '/' | '.' | '_' | '-')
            || (cfg!(windows) && matches!(c, '\\' | ':'))
    })
}

fn modified(program: &Path) -> Option<SystemTime> {
    std::fs::metadata(program)
        .and_then(|meta| meta.modified())
        .ok()
}

#[cfg(test)]
mod tests;
