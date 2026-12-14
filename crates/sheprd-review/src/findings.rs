//! Reconcile the PR and analytics feeds before splitting open and resolved rows.
use crate::{ChatInsights, Finding, FindingStatus, model::sort_findings};
use std::collections::HashMap;

fn scope(f: &Finding) -> (String, Option<u64>, crate::FindingKind) {
    (
        f.repository
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase(),
        f.pr_number,
        f.kind,
    )
}

fn discussion(f: &Finding) -> Option<&str> {
    f.url
        .as_deref()?
        .split_once("#discussion_r")
        .map(|(_, id)| id)
}

// The two APIs can assign unrelated ids and omit lines. Only pair unique
// counterparts across feeds, never two comments merely sharing a location.
type Location = (String, u64, String, String);
fn unique_rows(rows: &[Finding]) -> HashMap<Location, Option<usize>> {
    let mut index = HashMap::new();
    for (i, f) in rows.iter().enumerate() {
        if f.is_security() || f.title.is_empty() {
            continue;
        }
        if let (Some(repo), Some(pr), Some(path)) = (&f.repository, f.pr_number, &f.file_path) {
            index
                .entry((repo.to_ascii_lowercase(), pr, path.clone(), f.title.clone()))
                .and_modify(|slot| *slot = None)
                .or_insert(Some(i));
        }
    }
    index
}

pub(crate) fn combine(
    rows: &mut Vec<Finding>,
    incoming: Vec<Finding>,
    filtered_status: Option<FindingStatus>,
) {
    if incoming.is_empty() {
        return;
    }
    let mut pairs = HashMap::new();
    let existing = unique_rows(rows);
    for (key, index) in unique_rows(&incoming) {
        if let (Some(i), Some(&Some(j))) = (index, existing.get(&key)) {
            let (a, b) = (&rows[j], &incoming[i]);
            if a.line_start.zip(b.line_start).is_none_or(|(a, b)| a == b)
                && a.line_end.zip(b.line_end).is_none_or(|(a, b)| a == b)
                && discussion(a).zip(discussion(b)).is_none_or(|(a, b)| a == b)
                && (a.line_start.is_some()
                    || b.line_start.is_some()
                    || (!a.body.is_empty() && a.body == b.body))
            {
                pairs.insert(i, j);
            }
        }
    }
    let mut ids = HashMap::new();
    for (i, f) in rows.iter().enumerate() {
        ids.insert((scope(f), f.id.clone()), i);
    }
    for (i, mut other) in incoming.into_iter().enumerate() {
        if let Some(status) = filtered_status {
            other.status = status;
        }
        let key = (scope(&other), other.id.clone());
        let Some(j) = ids.get(&key).or_else(|| pairs.get(&i)).copied() else {
            ids.insert(key, rows.len());
            rows.push(other);
            continue;
        };
        let row = &mut rows[j];
        // A filtered comment response can supply omitted status. Open-only
        // analytics must never reopen the PR's resolved comment.
        if filtered_status.is_some() {
            row.status = other.status;
        }
        row.severity = row.severity.min(other.severity);
        row.line_start = row.line_start.or(other.line_start);
        row.line_end = row.line_end.or(other.line_end);
        if row.url.is_none() || discussion(&other).is_some() {
            row.url = other.url;
        }
        if row.body.is_empty() {
            row.body = other.body;
        }
        if row.file_path.is_none() {
            row.file_path = other.file_path;
        }
        if row.suggested_code.is_none() {
            row.suggested_code = other.suggested_code;
        }
    }
}

impl ChatInsights {
    /// Rebuild the rail lists after combining feeds or reconciling thread state.
    pub fn set_findings(&mut self, mut rows: Vec<Finding>) {
        sort_findings(&mut rows);
        (self.resolved_findings, rows) = rows
            .into_iter()
            .partition(|f| f.status == FindingStatus::Addressed);
        (self.security_findings, self.review_findings) =
            rows.into_iter().partition(Finding::is_security);
    }
}

#[cfg(test)]
mod tests {
    use crate::{ChatInsights, Severity, findings::combine, model::parse_comments};
    use serde_json::json;

    #[test]
    fn analytics_enrich_but_do_not_reopen_resolved_comments() {
        let mut rows = parse_comments(
            &json!([
                {"id":4906898179_u64,"body":"<img alt=\"P1\"> **Larger attachments fail**","filePath":"src/server/sheprd.rs","lineStart":499,"lineEnd":502,"severity":"P1","isResolved":true},
                {"id":"other","title":"Relay failures lose their cause","path":"src/server/sheprd.rs","line":298,"isAddressed":true},
                {"id":"open","title":"Still broken","path":"a","resolved":false}
            ]),
            Some("Org/App"),
            Some(1391),
        );
        let analytics = parse_comments(
            &json!([
                {"id":"uuid","title":"Larger attachments fail","path":"src/server/sheprd.rs"},
                {"id":"other","title":"Relay failures lose their cause","path":"src/server/sheprd.rs"},
                {"id":"info","title":"Still broken","path":"a","line":9,"priority":"P2"},
                {"id":"other","title":"Separate security finding","security":true}
            ]),
            Some("org/app"),
            Some(1391),
        );
        combine(&mut rows, analytics, None);
        let mut insights = ChatInsights::default();
        insights.set_findings(rows);
        assert_eq!(insights.resolved_findings.len(), 2);
        let first = &insights.resolved_findings[0];
        assert_eq!(first.id, "4906898179");
        assert_eq!(
            first.location().as_deref(),
            Some("src/server/sheprd.rs:499-502")
        );
        assert_eq!(first.severity, Severity::P1);
        assert_eq!(insights.security_findings.len(), 1);
        assert_eq!(insights.review_findings.len(), 1);
        assert_eq!(insights.review_findings[0].line_start, Some(9));
    }

    #[test]
    fn filtered_comments_supply_status_and_repeated_ids_are_scoped() {
        use crate::FindingStatus;
        let comments = |id: &str| {
            parse_comments(
                &json!([
                    {"id":id,"title":"Finding","path":"a","line":3}
                ]),
                Some("o/r"),
                Some(1),
            )
        };
        let mut rows = Vec::new();
        let mut repeated = comments("a");
        repeated.extend(comments("a"));
        combine(&mut rows, repeated, None);
        combine(&mut rows, comments("b"), Some(FindingStatus::Addressed));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status, FindingStatus::Addressed);
        combine(&mut rows, comments("a"), Some(FindingStatus::Open));
        assert_eq!(rows[0].status, FindingStatus::Open);
    }

    #[test]
    fn ambiguous_titles_conflicts_and_other_pulls_stay_separate() {
        let mut rows = parse_comments(
            &json!([
                {"title":"Repeated","path":"a","line":10},
                {"title":"Repeated","path":"a","line":20},
                {"title":"Different range","path":"a","line":10,"lineEnd":12},
                {"id":"shared","title":"Similar","path":"a","line":10}
            ]),
            Some("o/r"),
            Some(1),
        );
        let other = parse_comments(
            &json!([
                {"title":"Repeated","path":"a"},
                {"title":"Different range","path":"a","line":10,"lineEnd":13},
                {"id":"shared","title":"Similar","path":"a","line":10,"prNumber":2},
                {"id":"shared","title":"Similar","path":"a","line":10,"repository":"o/other"}
            ]),
            Some("o/r"),
            Some(1),
        );
        combine(&mut rows, other, None);
        assert_eq!(rows.len(), 8);
    }
}
