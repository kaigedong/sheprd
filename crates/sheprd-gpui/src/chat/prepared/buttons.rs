//! Action buttons an agent puts in its reply, one `::button[label](url)`
//! line each (`sheprd_chat_protocol::action_button`). Consecutive button
//! lines, blank lines between them allowed, make one row; the first button
//! of a row is its primary one.

use super::Part;
use sheprd_chat_protocol::action_button::{MAX_BUTTONS, button_line};

/// One button of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Button {
    pub(crate) label: String,
    /// What a click opens, as a link with the same destination in prose
    /// would: a web address, a file, or a `sheprd://` screen.
    pub(crate) url: String,
    /// When the link stops working, in Unix seconds; from then on the
    /// button draws muted and opens nothing.
    pub(crate) expires: Option<u64>,
}

impl Button {
    /// The button as the Markdown link a copy of the message holds.
    pub(crate) fn markdown(&self) -> String {
        format!("[{}]({})", self.label, self.url)
    }
}

/// What a button line of a message becomes.
pub(super) enum Line {
    Button(Button),
    /// Markdown for the prose: past [`MAX_BUTTONS`], or a destination no
    /// link opens, the line reads as the link a client without buttons
    /// shows.
    Link(String),
}

/// The buttons a message has drawn so far.
#[derive(Default)]
pub(super) struct Drawn(usize);

impl Drawn {
    /// What `line` becomes, when it is a button line.
    pub(super) fn line(&mut self, line: &str) -> Option<Line> {
        let button = button_line(line)?;
        let url = (self.0 < MAX_BUTTONS)
            .then(|| crate::chat::rich::link_target(button.url))
            .flatten();
        Some(match url {
            Some(url) => {
                self.0 += 1;
                Line::Button(Button {
                    label: button.label.to_owned(),
                    url,
                    expires: button.expires,
                })
            }
            None => Line::Link(format!("{}\n", button.markdown())),
        })
    }
}

/// Adds `button` to the row that ends `parts` when nothing but blank lines
/// came since, clearing them. Gives the button back when it starts a row.
pub(super) fn join(parts: &mut [Part], pending: &mut String, button: Button) -> Option<Button> {
    match parts.last_mut() {
        Some(Part::Buttons(row)) if pending.trim().is_empty() => {
            pending.clear();
            *row = row.iter().cloned().chain([button]).collect();
            None
        }
        _ => Some(button),
    }
}
