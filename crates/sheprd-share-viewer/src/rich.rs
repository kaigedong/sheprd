//! An agent's reply as the guest page draws it: the Markdown, and the lines a
//! Sheprd chat plays or shows rather than prints (`docs/rich-chat.md`):
//! bubble effects, interaction blocks, action buttons, suggested next
//! messages, and screen effects. Each line reads by the rule every Sheprd
//! reader shares ([`sheprd_chat_protocol::directive`],
//! [`sheprd_chat_protocol::next_step`], and
//! [`sheprd_chat_protocol::action_button`]); this only groups them.
//!
//! Everything here is the shared agent's text, so the page draws it as text
//! and formatting only: a button names its link without following it.

pub use card::{Card, Step};
use serde::Serialize;
use sheprd_chat_protocol::{
    action_button::{self, MAX_BUTTONS},
    directive::{self, Directive, Interaction, MAX_BUBBLES},
    next_step,
};

/// A reply split into what the page draws.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Rich {
    pub blocks: Vec<Block>,
    /// The suggested next messages, the main one first.
    pub next: Vec<String>,
    /// The first screen effect the reply plays, by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<&'static str>,
    /// Whether the reply asks for attention (`::wizz`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub wizz: bool,
}

/// One part of a reply, in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Markdown {
        text: String,
    },
    /// Markdown under an effect (`:::slam` … `:::`).
    Bubble {
        effect: &'static str,
        text: String,
    },
    /// An interaction block (`:::progress Title` … `:::`).
    Interaction(Card),
    /// A row of buttons, the first the main one.
    Buttons {
        buttons: Vec<Button>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Button {
    pub label: String,
    pub url: String,
    /// When the link stops working, in seconds since 1970 (UTC).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<u64>,
}

/// What the lines being read belong to.
enum Open {
    Prose,
    Bubble(&'static str, String),
    Interaction(Interaction, String, String),
}

/// A code fence's marker and length, as an opening line writes it.
fn fence(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let mark = trimmed.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let count = trimmed.chars().take_while(|c| *c == mark).count();
    // A backtick in a backtick fence's info string means inline code.
    if count < 3 || (mark == '`' && trimmed[count..].contains('`')) {
        return None;
    }
    Some((mark, count))
}

/// Whether `line` closes the fence `open` started.
fn closes_fence(line: &str, open: (char, usize)) -> bool {
    fence(line).is_some_and(|(mark, count)| {
        mark == open.0 && count >= open.1 && line.trim().chars().all(|c| c == mark)
    })
}

struct Reader {
    rich: Rich,
    prose: String,
    open: Open,
    bubbles: usize,
    buttons: usize,
    next: Vec<String>,
    /// Blank lines read after a row of buttons, which another button joins.
    blanks: usize,
}

impl Reader {
    fn flush(&mut self) {
        let text = std::mem::take(&mut self.prose);
        if !text.trim().is_empty() {
            self.rich.blocks.push(Block::Markdown { text });
        }
    }

    fn prose_line(&mut self, line: &str) {
        for _ in 0..std::mem::take(&mut self.blanks) {
            self.prose.push('\n');
        }
        self.prose.push_str(line);
        self.prose.push('\n');
    }

    fn button(&mut self, label: &str, url: &str, expires: Option<u64>) {
        self.buttons += 1;
        let button = Button {
            label: label.to_owned(),
            url: url.to_owned(),
            expires,
        };
        self.blanks = 0;
        // Button lines with only blank lines between them make one row.
        if self.prose.is_empty()
            && let Some(Block::Buttons { buttons }) = self.rich.blocks.last_mut()
        {
            buttons.push(button);
            return;
        }
        self.flush();
        self.rich.blocks.push(Block::Buttons {
            buttons: vec![button],
        });
    }

    /// A line outside any block or code fence.
    fn prose(&mut self, line: &str) {
        if let Some(next) = next_step::next_line(line) {
            self.next.push(next.to_owned());
            return;
        }
        if let Some(button) = action_button::button_line(line) {
            if self.buttons < MAX_BUTTONS {
                self.button(button.label, button.url, button.expires);
            } else {
                self.prose_line(&button.markdown());
            }
            return;
        }
        if line.trim().is_empty()
            && self.prose.is_empty()
            && matches!(self.rich.blocks.last(), Some(Block::Buttons { .. }))
        {
            self.blanks += 1;
            return;
        }
        match directive::line(line) {
            Some(Directive::Screen(directive::Screen::Wizz)) => self.rich.wizz = true,
            Some(Directive::Screen(effect)) => {
                self.rich.screen.get_or_insert(effect.name());
            }
            Some(Directive::Cue(_)) => {}
            Some(Directive::Bubble(opening)) if self.bubbles < MAX_BUBBLES => {
                self.flush();
                self.bubbles += 1;
                let mut text = String::new();
                if !opening.text.is_empty() {
                    text.push_str(opening.text);
                    text.push('\n');
                }
                if opening.closed {
                    self.rich.blocks.push(Block::Bubble {
                        effect: opening.effect.name(),
                        text,
                    });
                } else {
                    self.open = Open::Bubble(opening.effect.name(), text);
                }
            }
            // Past the most a message plays, a bubble shows its text.
            Some(Directive::Bubble(opening)) => self.prose_line(opening.text),
            Some(Directive::Interaction { kind, title }) => {
                self.flush();
                self.open = Open::Interaction(kind, title.to_owned(), String::new());
            }
            Some(Directive::Close) | None => self.prose_line(line),
        }
    }

    /// A line inside a bubble or interaction block.
    fn inside(&mut self, line: &str) {
        if next_step::next_line(line).is_some_and(|next| {
            self.next.push(next.to_owned());
            true
        }) {
            return;
        }
        match &mut self.open {
            Open::Prose => {}
            Open::Bubble(effect, text) => match directive::bubble_end(line) {
                Some(before) => {
                    if !before.is_empty() {
                        text.push_str(before);
                        text.push('\n');
                    }
                    let block = Block::Bubble {
                        effect,
                        text: std::mem::take(text),
                    };
                    self.rich.blocks.push(block);
                    self.open = Open::Prose;
                }
                None => {
                    // A bubble draws Markdown only, so a button in it is a
                    // link, as the desktop chat shows it.
                    match action_button::button_line(line) {
                        Some(button) => text.push_str(&button.markdown()),
                        None => text.push_str(line),
                    }
                    text.push('\n');
                }
            },
            Open::Interaction(kind, title, body) => {
                if directive::closes(line) {
                    let block = Block::Interaction(card::read(*kind, title, body));
                    self.rich.blocks.push(block);
                    self.open = Open::Prose;
                } else {
                    body.push_str(line);
                    body.push('\n');
                }
            }
        }
    }

    /// A line of code inside a block, kept as written.
    fn raw(&mut self, line: &str) {
        match &mut self.open {
            Open::Prose => self.prose_line(line),
            Open::Bubble(_, text) | Open::Interaction(_, _, text) => {
                text.push_str(line);
                text.push('\n');
            }
        }
    }

    /// Ends the reply: a block still open, as while it streams, reaches
    /// its end.
    fn finish(mut self) -> Rich {
        match std::mem::replace(&mut self.open, Open::Prose) {
            Open::Prose => {}
            Open::Bubble(effect, text) => self.rich.blocks.push(Block::Bubble { effect, text }),
            Open::Interaction(kind, title, body) => self
                .rich
                .blocks
                .push(Block::Interaction(card::read(kind, &title, &body))),
        }
        self.flush();
        self.rich.next = next_step::collect(self.next.iter().map(String::as_str));
        self.rich
    }
}

/// Reads `text`, an agent's reply.
pub fn read(text: &str) -> Rich {
    let mut reader = Reader {
        rich: Rich::default(),
        prose: String::new(),
        open: Open::Prose,
        bubbles: 0,
        buttons: 0,
        next: Vec::new(),
        blanks: 0,
    };
    let mut code: Option<(char, usize)> = None;
    for line in text.lines() {
        if let Some(open) = code {
            if closes_fence(line, open) {
                code = None;
            }
            reader.raw(line);
            continue;
        }
        if let Some(open) = fence(line) {
            code = Some(open);
            reader.raw(line);
            continue;
        }
        match reader.open {
            Open::Prose => reader.prose(line),
            _ => reader.inside(line),
        }
    }
    reader.finish()
}

mod card;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
