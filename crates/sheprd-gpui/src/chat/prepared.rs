//! What the view draws for an entry, prepared when the entry changes rather
//! than on every frame: message text parsed as Markdown with its Mermaid
//! and DOT fences split out as diagrams, its HTML fences as pages to preview, and
//! its picture links as pictures, pictures asked of [`Visuals`], and a tool
//! call's output and file changes summarized.

use super::{
    rich::{Breaks, Fence},
    visual::{Source, VisualId, Visuals},
};
use crate::{
    i18n::fl,
    release_notes::{self, Line},
};
use sheprd_chat_protocol::{
    Author, EDIT_OMITTED, EntryId, EntryKind, MAX_QUESTION_ANSWERS, MAX_QUESTION_TEXT,
    QuestionAnswer, Tool, ToolContent, ToolKind, ToolStatus, Transcript,
    directive::{self, Directive},
    next_step::next_line,
};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fmt::Write as _,
    rc::Rc,
};

mod browser;
pub(crate) mod buttons;
mod files;
mod picture;
pub(crate) mod tool;

/// Lines of a tool call's text output shown under it.
const TOOL_LINES: usize = 6;
/// How much of one answer is drawn: as much text as the program keeps for
/// an entry, with room for long code. A longer answer ends with a note.
pub(super) const MESSAGE: release_notes::Limits = release_notes::Limits {
    body: 256 * 1024,
    lines: 2_000,
    line: 4_000,
};

/// What ends an answer cut at [`MESSAGE`].
fn cut_note() -> String {
    fl!("chat-answer-cut")
}

/// Markdown prose as rich blocks, or as lines when it is too large to be
/// rich.
fn prose(text: &str, visuals: &mut Visuals) -> Part {
    prose_with(text, Breaks::Soft, visuals)
}

/// [`prose`], choosing what a single newline becomes.
fn prose_with(text: &str, breaks: Breaks, visuals: &mut Visuals) -> Part {
    match super::rich::parse_with(text, breaks, visuals) {
        Some(blocks) => Part::Rich(blocks.into()),
        None => Part::Text(message_lines(text)),
    }
}

/// An answer's Markdown lines, ending with a note when some are not shown;
/// Copy still takes the whole answer.
fn message_lines(text: &str) -> Rc<[Line]> {
    let (mut lines, cut) = release_notes::parse_within(text, MESSAGE);
    if cut {
        lines.push(release_notes::note(&cut_note()));
    }
    lines.into()
}

/// Diagrams drawn per message; later fences stay code.
const DIAGRAMS: usize = 8;
/// Pictures shown under one tool call.
const TOOL_IMAGES: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiffSummary {
    pub(crate) path: String,
    /// Absent when the two sides were not compared: the file changed, but
    /// by how much is unknown.
    pub(crate) lines: Option<LineChanges>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineChanges {
    pub(crate) added: usize,
    pub(crate) removed: usize,
}

impl std::ops::Add for LineChanges {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            added: self.added + other.added,
            removed: self.removed + other.removed,
        }
    }
}

impl DiffSummary {
    pub(crate) fn counted(path: String, added: usize, removed: usize) -> Self {
        Self {
            path,
            lines: Some(LineChanges { added, removed }),
        }
    }

    /// Adds another change to the same file. One unknown count makes the
    /// total unknown: a partial sum would read as the whole change.
    fn merge(&mut self, lines: Option<LineChanges>) {
        self.lines = self.lines.zip(lines).map(|(a, b)| a + b);
    }
}

/// The lines these changes add up to, unless one of them was not counted.
pub(crate) fn total_lines(diffs: &[DiffSummary]) -> Option<LineChanges> {
    diffs
        .iter()
        .try_fold(LineChanges::default(), |total, diff| {
            Some(total + diff.lines?)
        })
}

/// The files a finished edit changed without saying how, as when its sides
/// were too large to send: the file still changed. Locations are listed as
/// reported: a `:line` an agent added cannot be told from a name ending in
/// `:digits`, so neither is cut.
fn unshown_edits(tool: &Tool) -> &[String] {
    if tool.kind == ToolKind::Edit && tool.status == ToolStatus::Completed {
        &tool.locations
    } else {
        &[]
    }
}

/// Characters of a tool call's header.
const TOOL_HEADER: usize = 300;
/// Characters of a notice's folded line or the label above its answers.
const NOTICE_LABEL: usize = 240;
/// Characters of a folded thought's first line.
const FOLDED_THOUGHT: usize = 120;

/// What a tool call's title reads as, before it is cut to a header.
fn tool_label(title: &str) -> Cow<'_, str> {
    match title {
        "request_user_input" | "request_user_input_async" => Cow::Owned(fl!("chat-tool-ask-user")),
        _ => Cow::Borrowed(title),
    }
}

// The view and the selection document both draw these labels from the
// helpers below, so the drawn text always matches its selectable segment.

/// A tool call's header.
pub(super) fn tool_header(title: &str) -> String {
    crate::notifications::safe_text(&tool_label(title), TOOL_HEADER)
}

/// A notice's folded line, or the label above its answers.
pub(super) fn notice_label(text: &str) -> String {
    crate::notifications::safe_text(text, NOTICE_LABEL)
}

/// The first line of a folded thought with any text on it.
pub(super) fn folded_thought(text: &str) -> String {
    let first = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    crate::notifications::safe_text(first, FOLDED_THOUGHT)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ToolSummary {
    /// What each content item shows once the card opens.
    pub(crate) previews: Vec<tool::Preview>,
    pub(crate) diffs: Vec<DiffSummary>,
    /// An edit of the call was too large to send, so its files changed by
    /// amounts nobody counted, even where another edit was counted.
    pub(crate) omitted: bool,
    /// The first lines of its text output.
    pub(crate) lines: Vec<String>,
    /// Pictures it returned, the first [`TOOL_IMAGES`] of them.
    pub(crate) images: Vec<VisualId>,
    /// Text lines left out.
    pub(crate) more: usize,
    pub(crate) terminals: usize,
}

/// One stretch of a user or agent message.
#[derive(Debug)]
pub(crate) enum Part {
    Text(Rc<[Line]>),
    /// A standalone local file link, opened only when the person asks.
    File {
        id: VisualId,
        destination: String,
        blocks: Rc<[super::rich::Block]>,
    },
    Rich(Rc<[super::rich::Block]>),
    /// Markdown an agent wrapped in a bubble effect, as `:::slam` does.
    Bubble(super::effects::Bubble, Rc<[super::rich::Block]>),
    /// The pane effect an agent's message asks for, as a `::confetti` line
    /// does; it draws as the link that plays it again.
    Screen(super::effects::Screen),
    /// The title of a browser activity the agent has finished.
    BrowserComplete(String),
    /// A row of action buttons, from consecutive `::button[label](url)`
    /// lines; the first is the primary one.
    Buttons(Rc<[buttons::Button]>),
    /// A persistent interaction block (`:::modal`, `:::urgent`, `:::secret`,
    /// `:::progress`, `:::runbook`, `:::diff`, `:::spotlight`, `:::drop`, etc.).
    Interaction(Rc<crate::agent_interactions::ParsedInteraction>),
    /// A semantic audio + Edge Light cue (`::cue yubikey`).
    Cue(sheprd_control_protocol::protocol::modal::CueKind),
    Widget(Rc<super::widgets::Document>),
    /// A Mermaid or DOT fence that parsed, drawn as a diagram, with its
    /// source as code for when the user asks to see it.
    Diagram {
        chart: Rc<super::diagram::Chart>,
        code: tool::Code,
    },
    /// An HTML fence: a page the user may preview, or its source as code.
    /// One a running turn has not closed yet is `writing`: a card that
    /// counts its lines, its source shown only when asked.
    Html {
        code: tool::Code,
        writing: bool,
    },
    /// A `sheprd-luau` fence: a component running in the message, or its
    /// source as code (`super::widgets::luau`).
    Luau {
        code: tool::Code,
    },
    /// A picture on the agent's machine; herdr-acp adds it after the
    /// message, so the message only names it.
    Picture {
        alt: String,
    },
    /// A picture on the web, fetched once the user asks for it.
    Remote {
        id: VisualId,
        url: crate::browser::WebUrl,
        alt: String,
        caption: Option<String>,
    },
}

#[derive(Debug)]
pub(crate) enum Body {
    Message(Vec<Part>),
    UserTextFile(super::user_text_file::UserTextFile),
    /// Historical Q&A, with its readable copy payload prepared once as well.
    Answers {
        text: Rc<str>,
        parts: Vec<Part>,
    },
    /// An agent's compaction summary, folded.
    Summary(super::summary::Summary),
    Image(VisualId),
    Tool(ToolSummary),
}

impl Body {
    /// What this body draws. A tool's previews only count when `opened`: a
    /// folded card holds no slot of the budget message code shares.
    fn visuals(&self, opened: bool) -> impl Iterator<Item = VisualId> + '_ {
        let (parts, images): (&[Part], &[VisualId]) = match self {
            Self::Message(parts) | Self::Answers { parts, .. } => (parts, &[]),
            Self::Summary(_) | Self::UserTextFile(_) => (&[], &[]),
            Self::Image(id) => (&[], std::slice::from_ref(id)),
            Self::Tool(summary) => (&[], &summary.images),
        };
        parts
            .iter()
            .flat_map(|part| {
                let (own, blocks): (_, &[super::rich::Block]) = match part {
                    Part::Remote { id, .. } => (Some(*id), &[]),
                    Part::Html { code, .. } | Part::Luau { code } | Part::Diagram { code, .. } => {
                        (Some(code.id), &[])
                    }
                    Part::File { id, blocks, .. } => (Some(*id), &blocks[..]),
                    Part::Rich(blocks) | Part::Bubble(_, blocks) => (None, blocks),
                    Part::Text(_)
                    | Part::Widget(_)
                    | Part::Picture { .. }
                    | Part::Screen(_)
                    | Part::BrowserComplete(_)
                    | Part::Buttons(_)
                    | Part::Interaction(_)
                    | Part::Cue(_) => (None, &[]),
                };
                own.into_iter()
                    .chain(blocks.iter().flat_map(super::rich::Block::visuals))
            })
            .chain(images.iter().copied())
            .chain(
                match self {
                    Self::Tool(summary) if opened => &summary.previews[..],
                    _ => &[],
                }
                .iter()
                .flat_map(tool::Preview::codes)
                .map(|code| code.id),
            )
    }
}

/// One occurrence of a clickable picture. Identical textures may appear
/// in several entries, or twice in the same tool result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Picture {
    pub(crate) entry: EntryId,
    pub(crate) part: usize,
    pub(crate) id: VisualId,
}

impl Picture {
    pub(crate) fn new(entry: EntryId, part: usize, id: VisualId) -> Self {
        Self { entry, part, id }
    }
}

/// Bodies by entry, each with the revision it was prepared at, and the
/// pictures they draw.
pub(crate) struct Prepared {
    bodies: HashMap<EntryId, (u64, Rc<Body>)>,
    /// Files the transcript's tool calls changed, first change first, with
    /// their lines added and removed summed.
    changed: Vec<DiffSummary>,
    /// Each sub-agent's steps, by its call id, in order.
    steps: HashMap<String, Vec<EntryId>>,
    pub(super) pictures: Vec<Picture>,
    text: super::selection::Document,
    pub(crate) visuals: Visuals,
    /// The rule a sent message meets to show as a file; `None` never does.
    long_message: Option<crate::config::chat::LongText>,
    /// Diagram fences are drawn rather than left as code; off, none is
    /// parsed at all.
    diagrams: bool,
}

impl Default for Prepared {
    fn default() -> Self {
        Self {
            bodies: HashMap::new(),
            changed: Vec::new(),
            steps: HashMap::new(),
            pictures: Vec::new(),
            text: super::selection::Document::default(),
            visuals: Visuals::default(),
            long_message: None,
            diagrams: true,
        }
    }
}

impl Prepared {
    pub(crate) fn body(&self, id: EntryId) -> Option<Rc<Body>> {
        self.bodies.get(&id).map(|(_, body)| body.clone())
    }

    /// Whether the message part at `key` is still the card `document`.
    pub(crate) fn shows_widget(
        &self,
        (entry, part): super::widgets::Key,
        document: &super::widgets::Document,
    ) -> bool {
        self.bodies.get(&entry).is_some_and(|(_, body)| {
            matches!(&**body, Body::Message(parts)
                if matches!(parts.get(part), Some(Part::Widget(shown))
                    if shown.source == document.source))
        })
    }

    /// Whether the message part at `key` is a Luau component of `source`.
    pub(crate) fn shows_luau(&self, (entry, part): super::widgets::Key, source: &str) -> bool {
        self.bodies.get(&entry).is_some_and(|(_, body)| {
            matches!(&**body, Body::Message(parts)
                if matches!(parts.get(part), Some(Part::Luau { code })
                    if &*code.source == source))
        })
    }

    pub(crate) fn changed(&self) -> &[DiffSummary] {
        &self.changed
    }

    /// The steps the sub-agent of the call `call` took, in order.
    pub(crate) fn steps(&self, call: &str) -> &[EntryId] {
        self.steps.get(call).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn text(&self) -> &super::selection::Document {
        &self.text
    }

    /// Remote links display their destination beside the label. Keep the
    /// cached selection projection in the same coordinate system as the view.
    pub(crate) fn set_remote_links(&mut self, remote: bool) {
        self.text.set_remote_links(remote);
    }

    /// Apply before `update`: folded records contribute only their visible
    /// label/gist, never undisclosed source text between selected messages.
    pub(super) fn set_inspected_tool(&mut self, id: Option<EntryId>) {
        self.text.inspected_tool = id;
    }

    pub(crate) fn set_expanded(&mut self, expanded: &HashSet<EntryId>) {
        self.text.set_expanded(expanded);
    }

    /// Sets the rule a sent message meets to show as a file. When it moved,
    /// forgets the bodies so the next [`Self::update`] prepares them again,
    /// and says so.
    pub(crate) fn set_long_message(&mut self, rule: Option<crate::config::chat::LongText>) -> bool {
        if self.long_message == rule {
            return false;
        }
        self.long_message = rule;
        self.forget_text();
        true
    }

    /// Apply before `update`: the diagram fences shown as their source,
    /// whose text is selectable then.
    pub(crate) fn set_diagram_sources(&mut self, sources: &HashSet<super::page::PageKey>) {
        self.text.set_diagram_sources(sources);
    }

    /// Whether diagram fences are drawn, as `[features] chat_diagrams`
    /// says. A change drops the prepared bodies, so the next [`Self::update`]
    /// prepares every message again with or without its diagrams. Says
    /// whether it changed.
    #[cfg(feature = "diagram")]
    pub(crate) fn set_diagrams(&mut self, diagrams: bool) -> bool {
        if self.diagrams == diagrams {
            return false;
        }
        self.diagrams = diagrams;
        self.forget_text();
        // A fence's code block shares its chart's identity, so off, the
        // charts go now rather than when their messages do.
        if !diagrams {
            self.visuals.charts.retain(&HashSet::new());
        }
        true
    }

    /// Notes the formulas and code of a row the lazy list drew. A folded
    /// card's source stays out, as it does from the budget.
    pub(crate) fn request_visible(&self, id: EntryId, opened: bool) {
        let Some((_, body)) = self.bodies.get(&id) else {
            return;
        };
        match &**body {
            Body::Message(parts) | Body::Answers { parts, .. } => {
                for part in parts {
                    match part {
                        Part::Rich(blocks) | Part::Bubble(_, blocks) => {
                            for block in &**blocks {
                                block.request_visible(&self.visuals);
                            }
                        }
                        Part::Html { code, .. }
                        | Part::Luau { code }
                        | Part::Diagram { code, .. } => code.request_visible(&self.visuals),
                        _ => {}
                    }
                }
            }
            Body::Image(id) => self.visuals.mark_image_visible(*id),
            Body::Tool(summary) => {
                for id in &summary.images {
                    self.visuals.mark_image_visible(*id);
                }
                if opened {
                    for preview in &summary.previews {
                        preview.request_visible(&self.visuals);
                    }
                }
            }
            _ => {}
        }
    }

    /// The entries that draw `visual`, to measure again once it lands.
    pub(crate) fn drawing(&self, visual: VisualId) -> impl Iterator<Item = EntryId> + '_ {
        self.bodies
            .iter()
            .filter(move |(_, (_, body))| body.visuals(true).any(|id| id == visual))
            .map(|(id, _)| *id)
    }

    /// Prepares the entries whose revision moved and forgets those gone.
    pub(crate) fn update(&mut self, transcript: &Transcript, keys: &[(EntryId, u64)]) {
        let live: HashSet<EntryId> = keys.iter().map(|(id, _)| *id).collect();
        self.bodies.retain(|id, _| live.contains(id));
        for (entry, (_, revision)) in transcript.entries.iter().zip(keys) {
            if self
                .bodies
                .get(&entry.id)
                .is_some_and(|(prepared, _)| prepared == revision)
            {
                continue;
            }
            let visuals = &mut self.visuals;
            let body = match &entry.kind {
                EntryKind::User { text, files, .. } => {
                    let file = self.long_message.and_then(|rule| {
                        super::user_text_file::UserTextFile::from_prompt(text, *files, rule)
                    });
                    match file {
                        Some(file) => Body::UserTextFile(file),
                        None => Body::Message(message(
                            text,
                            Author::User,
                            self.diagrams,
                            false,
                            visuals,
                        )),
                    }
                }
                EntryKind::Notice { answers, .. } if !answers.is_empty() => {
                    let text: Rc<str> = answers_text(answers).into();
                    let parts = vec![prose(&text, visuals)];
                    Body::Answers { text, parts }
                }
                EntryKind::Agent { text } => {
                    let (lines, cut) = release_notes::parse_within(text, MESSAGE);
                    match super::summary::summary(&lines) {
                        Some(mut summary) => {
                            if cut {
                                summary.lines.push(release_notes::note(&cut_note()));
                            }
                            Body::Summary(summary)
                        }
                        None => {
                            let writing = revision & super::session::STREAMING != 0;
                            Body::Message(message(
                                text,
                                Author::Agent,
                                self.diagrams,
                                writing,
                                visuals,
                            ))
                        }
                    }
                }
                EntryKind::Image { image, .. } => Body::Image(visuals.want_image(image)),
                EntryKind::Tool(tool) => Body::Tool(summarize(&tool.content, tool.kind, visuals)),
                _ => {
                    self.bodies.remove(&entry.id);
                    continue;
                }
            };
            self.bodies.insert(entry.id, (*revision, Rc::new(body)));
        }
        self.text.update(transcript, keys, &self.bodies);
        for id in self.text.expanded() {
            if let Some((_, body)) = self.bodies.get(id)
                && let Body::Tool(summary) = &**body
            {
                for preview in &summary.previews {
                    preview.request(&mut self.visuals);
                }
            }
        }
        self.steps.clear();
        for entry in &transcript.entries {
            if let EntryKind::Tool(tool) = &entry.kind
                && let Some(parent) = &tool.parent
            {
                self.steps.entry(parent.clone()).or_default().push(entry.id);
            }
        }
        self.pictures.clear();
        self.changed.clear();
        let mut changed_index: HashMap<String, usize> = HashMap::new();
        for entry in &transcript.entries {
            let Some((_, body)) = self.bodies.get(&entry.id) else {
                continue;
            };
            let picture = |part, id| Picture::new(entry.id, part, id);
            match &**body {
                Body::Image(id) => self.pictures.push(picture(0, *id)),
                Body::Tool(tool) => self.pictures.extend(
                    tool.images
                        .iter()
                        .enumerate()
                        .map(|(part, id)| picture(part, *id)),
                ),
                Body::Message(parts) | Body::Answers { parts, .. } => {
                    self.pictures
                        .extend(
                            parts
                                .iter()
                                .enumerate()
                                .filter_map(|(part, item)| match item {
                                    Part::Remote { id, .. } => Some(picture(part, *id)),
                                    _ => None,
                                }),
                        )
                }
                Body::Summary(_) | Body::UserTextFile(_) => {}
            }
            let Body::Tool(summary) = &**body else {
                continue;
            };
            let unshown = match &entry.kind {
                EntryKind::Tool(tool) if summary.diffs.is_empty() || summary.omitted => {
                    unshown_edits(tool)
                }
                _ => &[],
            };
            let unshown = unshown.iter().map(|location| DiffSummary {
                path: location.clone(),
                lines: None,
            });
            for diff in summary.diffs.iter().cloned().chain(unshown) {
                match changed_index.get(&diff.path).copied() {
                    Some(index) => self.changed[index].merge(diff.lines),
                    None => {
                        let index = self.changed.len();
                        changed_index.insert(diff.path.clone(), index);
                        self.changed.push(diff);
                    }
                }
            }
        }
        let live: HashSet<VisualId> = self
            .bodies
            .iter()
            .flat_map(|(id, (_, body))| body.visuals(self.text.expanded().contains(id)))
            .collect();
        self.visuals.retain(&live);
    }

    /// Drops the prepared bodies and their selectable text, keeping the
    /// pictures, so the next [`Self::update`] writes every label again in
    /// the language now shown.
    pub(crate) fn forget_text(&mut self) {
        self.bodies.clear();
        self.text.clear();
    }

    /// Starts over, as after a snapshot that may reuse entry ids.
    pub(crate) fn clear(&mut self) {
        self.bodies.clear();
        self.pictures.clear();
        self.changed.clear();
        self.steps.clear();
        self.text.clear();
        self.visuals.clear();
    }
}

/// Readable history and its copy payload share the same bounded Markdown.
/// Only rich Markdown parses this text; HTML/widget fences remain code.
pub(super) fn answers_text(answers: &[QuestionAnswer]) -> String {
    let mut source = String::new();
    let mut remaining = MAX_QUESTION_TEXT;
    let mut truncated = answers.len() > MAX_QUESTION_ANSWERS;
    'answers: for (index, answer) in answers.iter().take(MAX_QUESTION_ANSWERS).enumerate() {
        if index > 0 {
            source.push_str("\n\n");
        }
        let _ = write!(
            source,
            "**{}**\n\n",
            fl!("chat-question-number", number = index + 1)
        );
        let answer_label = format!("\n\n**{}**\n\n", fl!("chat-question-answer"));
        for (label, text) in [
            ("", &answer.question),
            (answer_label.as_str(), &answer.answer),
        ] {
            source.push_str(label);
            let end = text.floor_char_boundary(remaining.min(text.len()));
            source.push_str(&text[..end]);
            remaining -= end;
            if end < text.len() {
                truncated = true;
                break 'answers;
            }
        }
    }
    if truncated {
        let _ = write!(source, "\n\n{}", fl!("chat-question-truncated"));
    }
    source
}

/// A message as Markdown text with its diagrams, pages, and
/// pictures between it. Only a closed fence becomes a diagram or a page, so
/// one still streaming shows as code, but for a page the agent is still
/// `writing`, which shows as a card. A user's own text is shown as Markdown,
/// but only an agent's reply can become a live card or a page preview:
/// pasting an earlier reply must not turn the user's bubble into a form that
/// sends prompts.
fn message(
    text: &str,
    author: Author,
    diagrams_on: bool,
    writing: bool,
    visuals: &mut Visuals,
) -> Vec<Part> {
    let end = MESSAGE
        .clip(text)
        .split_inclusive('\n')
        .take(MESSAGE.lines)
        .map(str::len)
        .sum();
    let cut = end < text.len();
    let text = &text[..end];
    // A person's newline is a line they meant; an agent's may only wrap.
    let breaks = match author {
        Author::User => Breaks::Hard,
        Author::Agent => Breaks::Soft,
    };
    let mut parts = Vec::new();
    let mut markdown = String::new();
    let mut remaining = if author == Author::Agent {
        sheprd_chat_protocol::MAX_ATTACHMENTS
    } else {
        0
    };
    let mut flush = |text: &mut String, parts: &mut Vec<Part>, visuals: &mut Visuals| {
        if !text.trim().is_empty() {
            match super::rich::parse_with(text, breaks, visuals) {
                Some(blocks) => parts.extend(files::split(blocks, &mut remaining)),
                None => parts.push(Part::Text(message_lines(text))),
            }
        }
        text.clear();
    };
    let mut lines = text.split_inclusive('\n');
    let (mut diagrams, mut pages, mut widgets, mut bubbles) = (0, 0, 0, 0);
    let mut screen = None;
    let mut drawn = buttons::Drawn::default();
    let browser_title = browser::title_parser(text);
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        let indentation = &line[..line.len() - trimmed.len()];
        if indentation.len() > 3 || !indentation.chars().all(|ch| ch == ' ') {
            markdown.push_str(line);
            continue;
        }
        if author == Author::Agent {
            // A suggested next message is for a phone's button, never shown.
            if next_line(line).is_some() {
                continue;
            }
            if let Some(title) = browser_title(trimmed) {
                flush(&mut markdown, &mut parts, visuals);
                parts.push(Part::BrowserComplete(title));
                continue;
            }
            match drawn.line(line) {
                Some(buttons::Line::Button(button)) => {
                    if let Some(button) = buttons::join(&mut parts, &mut markdown, button) {
                        flush(&mut markdown, &mut parts, visuals);
                        parts.push(Part::Buttons(Rc::new([button])));
                    }
                    continue;
                }
                Some(buttons::Line::Link(link)) => {
                    markdown.push_str(&link);
                    continue;
                }
                None => {}
            }
            match directive::line(line) {
                // Only the first pane effect plays; later ones are dropped too.
                Some(Directive::Screen(effect)) => {
                    screen = screen.or(Some(effect));
                    continue;
                }
                Some(Directive::Cue(name)) => {
                    if let Some(cue) =
                        sheprd_control_protocol::protocol::modal::CueKind::parse(name)
                    {
                        flush(&mut markdown, &mut parts, visuals);
                        parts.push(Part::Cue(cue));
                        continue;
                    }
                }
                Some(Directive::Interaction { kind, title }) => {
                    flush(&mut markdown, &mut parts, visuals);
                    let mut inner = String::new();
                    let mut code: Option<Fence<'_>> = None;
                    for line in lines.by_ref() {
                        match &code {
                            Some(fence) if fence.closes(line) => code = None,
                            Some(_) => {}
                            None if directive::closes(line) => break,
                            None if next_line(line).is_some() => continue,
                            None => code = Fence::open(line),
                        }
                        inner.push_str(line);
                    }
                    let parsed = crate::agent_interactions::parse::parse_block(kind, title, &inner);
                    parts.push(Part::Interaction(Rc::new(parsed)));
                    continue;
                }
                Some(Directive::Bubble(opening)) if bubbles < directive::MAX_BUBBLES => {
                    flush(&mut markdown, &mut parts, visuals);
                    bubbles += 1;
                    let inner = super::effects::bubble_text(opening, &mut lines);
                    if !inner.trim().is_empty() {
                        parts.push(match prose(&inner, visuals) {
                            Part::Rich(blocks) => Part::Bubble(opening.effect, blocks),
                            // Too large to be rich: shown, but without its effect.
                            text => text,
                        });
                    }
                    continue;
                }
                _ => {}
            }
        }
        if let Some(part) = picture::parse(line) {
            flush(&mut markdown, &mut parts, visuals);
            parts.push(part);
            continue;
        }
        let Some(fence) = Fence::open(line) else {
            markdown.push_str(line);
            continue;
        };
        let info = fence.info;
        let kind = if diagrams_on && super::diagram::is_diagram(info) && diagrams < DIAGRAMS {
            Embed::Diagram
        } else if author == Author::Agent && info.eq_ignore_ascii_case("html") && pages < PAGES {
            Embed::Page
        } else if author == Author::Agent
            && info.eq_ignore_ascii_case("herdr-ui")
            && widgets < WIDGETS
        {
            Embed::Widget
        } else if author == Author::Agent
            && info.eq_ignore_ascii_case(super::widgets::luau::FENCE)
            && widgets < WIDGETS
        {
            Embed::Luau
        } else {
            Embed::Code
        };
        let mut source = String::new();
        let mut closed = false;
        let mut block = line.to_owned();
        for inner in lines.by_ref() {
            block.push_str(inner);
            if fence.closes(inner) {
                closed = true;
                break;
            }
            source.push_str(inner);
        }
        let limit = match kind {
            Embed::Diagram => super::diagram::MAX_SOURCE,
            Embed::Page => MAX_PAGE,
            Embed::Widget => super::widgets::MAX_SOURCE,
            Embed::Luau => super::widgets::luau::MAX_SOURCE,
            Embed::Code => MESSAGE.body,
        };
        if source.trim().is_empty() || source.len() > limit {
            markdown.push_str(&block);
            continue;
        }
        // An open fence takes the rest of the message: a page still being
        // written counts its lines rather than scroll its code by.
        if !closed && !(writing && matches!(kind, Embed::Page)) {
            markdown.push_str(&block);
            continue;
        }
        match kind {
            // Markdown draws code fences itself, in place in the prose.
            Embed::Code => markdown.push_str(&block),
            Embed::Widget => match super::widgets::Document::parse(&source) {
                Ok(document) => {
                    flush(&mut markdown, &mut parts, visuals);
                    widgets += 1;
                    parts.push(Part::Widget(Rc::new(document)));
                }
                Err(_) => markdown.push_str(&block),
            },
            // One that does not parse, or is past the caps, stays code.
            Embed::Diagram => {
                let code = tool::Code::new(info, source.into());
                match visuals.charts.chart(code.id, info, &code.source) {
                    Some(chart) => {
                        flush(&mut markdown, &mut parts, visuals);
                        diagrams += 1;
                        parts.push(Part::Diagram { chart, code });
                    }
                    None => markdown.push_str(&block),
                }
            }
            Embed::Luau => {
                flush(&mut markdown, &mut parts, visuals);
                widgets += 1;
                parts.push(Part::Luau {
                    code: tool::Code::new("luau", source.into()),
                });
            }
            Embed::Page => {
                flush(&mut markdown, &mut parts, visuals);
                pages += 1;
                parts.push(Part::Html {
                    code: tool::Code::new("html", source.into()),
                    writing: !closed,
                });
            }
        }
    }
    flush(&mut markdown, &mut parts, visuals);
    if parts.is_empty() {
        parts.push(prose_with("", breaks, visuals));
    }
    parts.extend(screen.map(Part::Screen));
    if cut {
        let note = release_notes::note(&cut_note());
        match parts.last_mut() {
            // Lines cut for their own length already end with the note.
            Some(Part::Text(lines)) if lines.last() == Some(&note) => {}
            Some(Part::Text(lines)) => *lines = lines.iter().cloned().chain([note]).collect(),
            _ => parts.push(Part::Text(vec![note].into())),
        }
    }
    parts
}

/// What a closed fence becomes.
enum Embed {
    Code,
    Diagram,
    Page,
    Widget,
    Luau,
}

/// Cards and Luau components per message; excess ones remain readable
/// source.
const WIDGETS: usize = 4;

/// Pages per message; later HTML fences stay code.
const PAGES: usize = 4;
/// Bytes of an HTML fence shown as a page; a longer one stays code.
pub(crate) const MAX_PAGE: usize = 256 * 1024;

pub(crate) fn summarize(
    content: &[ToolContent],
    kind: ToolKind,
    visuals: &mut Visuals,
) -> ToolSummary {
    let mut summary = ToolSummary::default();
    for (index, item) in content.iter().enumerate() {
        let preview = tool::preview(index, item, kind, &mut summary.diffs);
        match item {
            ToolContent::Text { text } => {
                // Arguments read as what they ask for, not as JSON.
                let shown = preview.as_ref().map_or(&**text, |item| &*item.code.source);
                for line in shown.lines().filter(|line| !line.trim().is_empty()) {
                    if summary.lines.len() < TOOL_LINES {
                        summary
                            .lines
                            .push(crate::notifications::safe_text(line, 400));
                    } else {
                        summary.more += 1;
                    }
                }
            }
            ToolContent::Diff { .. } => {}
            ToolContent::Image { image } => {
                if summary.images.len() < TOOL_IMAGES {
                    summary.images.push(visuals.want_image(image));
                }
            }
            ToolContent::Terminal { .. } => summary.terminals += 1,
        }
        summary.previews.extend(preview);
    }
    summary.omitted = content
        .iter()
        .any(|item| matches!(item, ToolContent::Text { text } if text == EDIT_OMITTED));
    if summary.omitted {
        // A fragment that fit is only part of the change; its count alone
        // would read as the whole.
        for diff in &mut summary.diffs {
            diff.lines = None;
        }
    }
    summary
}
