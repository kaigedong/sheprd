//! An action button an agent puts in its reply, written as a line of its
//! own (`docs/rich-chat.md`, Action buttons):
//!
//! ```text
//! The Android build is ready.
//! ::button[Install with OTA](https://example.com/ota/abc)
//! ::button[Open the PR](https://github.com/o/r/pull/1)
//! ```
//!
//! Consecutive button lines, blank lines between them allowed, draw as one
//! row of buttons; the first is the primary one. A tap opens the link as
//! the same link in prose would. A client that draws no buttons shows the
//! label as a link. Each reader of a reply skips code fences itself; this
//! is the rule for one line outside them.
//!
//! A link that stops working, such as an install link open for an hour,
//! names when, in UTC, and from then on its button draws muted and no
//! longer opens it:
//!
//! ```text
//! ::button[Install with OTA](https://example.com/ota/abc){expires=2026-12-11T18:42:00Z}
//! ```

/// The most characters a label may have; a line with a longer one is not a
/// button and shows as written.
pub const MAX_LABEL_CHARS: usize = 40;

/// The most bytes a destination may have.
pub const MAX_URL_BYTES: usize = 2_048;

/// The most buttons a reply draws; later button lines show as links.
pub const MAX_BUTTONS: usize = 8;

/// One `::button[label](url)` line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionButton<'a> {
    /// The label, trimmed, 1 to [`MAX_LABEL_CHARS`] characters, without
    /// brackets or control characters.
    pub label: &'a str,
    /// The destination, trimmed, without whitespace or parentheses, 1 to
    /// [`MAX_URL_BYTES`] bytes. Whether it may be opened is the client's
    /// link rule.
    pub url: &'a str,
    /// When the link stops working, in seconds since the Unix epoch, from
    /// a `{expires=YYYY-MM-DDTHH:MM:SSZ}` suffix; `None` without one.
    pub expires: Option<u64>,
}

impl ActionButton<'_> {
    /// The button as an ordinary Markdown link, for a reader that draws
    /// no buttons.
    pub fn markdown(&self) -> String {
        format!("[{}]({})", self.label, self.url)
    }

    /// Whether the link has stopped working at `now`, in seconds since the
    /// Unix epoch.
    pub fn expired(&self, now: u64) -> bool {
        self.expires.is_some_and(|expires| now >= expires)
    }
}

/// The suffix that marks a button's link as working until `expires`, in
/// seconds since the Unix epoch: `{expires=2026-12-11T18:42:00Z}`.
pub fn expiry_suffix(expires: u64) -> String {
    let days = expires / 86_400;
    let secs = expires % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{{expires={year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z}}",
        secs / 3_600,
        secs / 60 % 60,
        secs % 60
    )
}

/// The button `line` of an agent's reply draws: indented by three spaces at
/// most and no tab, then `::button[label](url)` and nothing after it but
/// spaces. `None` when the line is anything else.
pub fn button_line(line: &str) -> Option<ActionButton<'_>> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || trimmed.starts_with('\t') {
        return None;
    }
    let rest = trimmed.trim_end().strip_prefix("::button[")?;
    let (label, rest) = rest.split_once("](")?;
    let (rest, expires) = match rest.strip_suffix('}') {
        Some(rest) => {
            let (rest, stamp) = rest.rsplit_once("){expires=")?;
            (rest, Some(parse_utc(stamp)?))
        }
        None => (rest.strip_suffix(')')?, None),
    };
    let url = rest;
    let label = label.trim();
    let url = url.trim();
    let label_ok = (1..=MAX_LABEL_CHARS).contains(&label.chars().count())
        && !label
            .chars()
            .any(|c| c.is_control() || c == '[' || c == ']');
    let url_ok = (1..=MAX_URL_BYTES).contains(&url.len())
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '(' || c == ')');
    (label_ok && url_ok).then_some(ActionButton {
        label,
        url,
        expires,
    })
}

/// `YYYY-MM-DDTHH:MM:SSZ` as seconds since the Unix epoch; `None` for any
/// other form or an impossible date, and for dates before 1970.
fn parse_utc(stamp: &str) -> Option<u64> {
    let b = stamp.as_bytes();
    let shape = b.len() == 20
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && b[19] == b'Z';
    if !shape {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<u64> {
        let digits = stamp.get(range)?;
        digits
            .bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| digits.parse().ok())?
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if year < 1970 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day)?;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Days since 1970-01-01 of a proleptic Gregorian date, after Howard
/// Hinnant's `days_from_civil`; `None` for a day the month lacks.
fn days_from_civil(year: u64, month: u64, day: u64) -> Option<u64> {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let month_days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let last = month_days.get(usize::try_from(month - 1).ok()?)?;
    if day == 0 || day > *last {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = y / 400;
    let yoe = y % 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe).checked_sub(719_468)
}

/// The date of `days` since 1970-01-01: the inverse of [`days_from_civil`].
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}
