//! A terminal's final screen can replace the task with the actual outcome.
//! Only excerpt mode reads the screen.

use crate::push::{Kind, Notification, plain::verdict, triggers::summary};

pub(crate) fn recapped(mut finished: Notification, workspace: &str, recap: &str) -> Notification {
    if finished.kind == Kind::TerminalDone {
        let headline = verdict(recap);
        if !headline.is_empty() {
            (finished.title, finished.body) = summary(workspace, &headline, "Done");
        }
    }
    finished
}
