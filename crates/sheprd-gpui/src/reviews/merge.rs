//! One chat's findings from every enabled review service, merged: sorted by
//! severity, and a finding two services both report (same file, line, and
//! kind) shown once, tagged with both. Only the chat's own pull requests'
//! findings show, open first and resolved apart.

use crate::i18n::fl;
use crate::reviews::{InsightsKey, store::ReviewStore};
use sheprd_review::{ChatInsights, Finding};

/// One service's part of a chat's review.
pub(crate) struct ServiceView<'a> {
    pub(crate) id: &'a str,
    pub(crate) name: &'a str,
    pub(crate) tag: String,
    pub(crate) insights: Option<&'a ChatInsights>,
    pub(crate) signed_in: bool,
    pub(crate) can_review: bool,
    /// Its last read failed: its findings may be missing.
    pub(crate) failed: bool,
    /// Its sign-in lacks a permission the reads need.
    pub(crate) needs_sign_in: bool,
}

/// A finding with every service that reported it.
pub(crate) struct MergedFinding<'a> {
    pub(crate) finding: &'a Finding,
    /// Id of the first service reporting it, which drafts its fix.
    pub(crate) service: &'a str,
    /// Tags of every service reporting it, first one first.
    pub(crate) tags: Vec<String>,
    /// Names of every service reporting it, for the hover text.
    pub(crate) names: Vec<&'a str>,
    /// Ids of every service reporting it, which tags and names follow.
    services: Vec<&'a str>,
}

impl MergedFinding<'_> {
    /// Id unique across services: `service:finding`.
    pub(crate) fn qualified_id(&self) -> String {
        qualified_id(self.service, &self.finding.id)
    }
}

/// `service:finding`, the id a mod or row names a finding by.
fn qualified_id(service: &str, finding: &str) -> String {
    format!("{service}:{finding}")
}

/// A chat's review across services.
pub(crate) struct ChatReviews<'a> {
    pub(crate) services: Vec<ServiceView<'a>>,
    /// Open on the chat's own pull requests.
    pub(crate) findings: Vec<MergedFinding<'a>>,
    /// Resolved on the chat's own pull requests.
    pub(crate) resolved: Vec<MergedFinding<'a>>,
}

impl ChatReviews<'_> {
    /// Whether any service returned something to show.
    pub(crate) fn has_content(&self) -> bool {
        self.services
            .iter()
            .any(|s| s.insights.is_some_and(ChatInsights::has_content))
    }

    /// Whether any service's read failed in part: findings may be missing,
    /// so the section never passes for a clean review.
    pub(crate) fn incomplete(&self) -> bool {
        self.services
            .iter()
            .any(|s| s.failed || (s.signed_in && s.insights.is_none_or(|i| i.incomplete)))
    }

    /// Whether the Review button has a service to ask.
    pub(crate) fn can_review(&self) -> bool {
        self.services.iter().any(|s| s.can_review)
    }

    /// Whether any service is signed in.
    pub(crate) fn signed_in(&self) -> bool {
        self.services.iter().any(|s| s.signed_in)
    }

    /// Each service's best confidence score, as `(name, score)`.
    pub(crate) fn confidences(&self) -> Vec<(&str, u8)> {
        self.services
            .iter()
            .filter_map(|s| Some((s.name, s.insights?.best_confidence()?)))
            .collect()
    }

    /// Whether more than one service is in play, so rows show source tags.
    pub(crate) fn several(&self) -> bool {
        self.services.len() > 1
    }

    /// The confidence scores: `Confidence 4/5` from one service, each
    /// service's own (`Greptile 5/5 · Sheprd Reviewer 4/5`) from several.
    pub(crate) fn confidence_label(&self) -> Option<String> {
        let scores = self.confidences();
        match scores.as_slice() {
            [] => None,
            [(_, score)] if !self.several() => Some(fl!("reviews-rail-confidence", score = *score)),
            _ => Some(
                scores
                    .iter()
                    .map(|(name, score)| {
                        fl!(
                            "reviews-rail-confidence-from",
                            service = *name,
                            score = *score
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" · "),
            ),
        }
    }

    /// The section's summary: the open count, why it may be wrong, or the
    /// confidence when nothing is open.
    pub(crate) fn summary_label(&self) -> String {
        let total = self.findings.len();
        if self.services.iter().any(|s| s.needs_sign_in) {
            return fl!("reviews-rail-sign-in-again");
        }
        if self
            .services
            .iter()
            .any(|s| s.signed_in && !s.failed && s.insights.is_none())
        {
            return fl!("reviews-rail-loading");
        }
        if self.incomplete() {
            return fl!("reviews-rail-incomplete");
        }
        if total == 0
            && let Some(confidence) = self.confidence_label()
        {
            return confidence;
        }
        fl!("reviews-rail-open-count", count = total)
    }

    /// The footer: confidence and the pull request Review queues.
    pub(crate) fn footer_label(&self, primary_pr: Option<u64>) -> String {
        [
            self.confidence_label(),
            primary_pr.map(|number| fl!("reviews-rail-pr", number = number)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    /// `+N more` past `rows` findings, or empty.
    pub(crate) fn more_label(&self, rows: usize) -> String {
        let total = self.findings.len();
        if total > rows {
            fl!("reviews-rail-more", count = total - rows)
        } else {
            String::new()
        }
    }
}

impl ReviewStore {
    /// `key`'s findings across every enabled service.
    pub(crate) fn chat(&self, key: &InsightsKey) -> ChatReviews<'_> {
        let services: Vec<ServiceView<'_>> = self
            .services()
            .iter()
            .map(|state| ServiceView {
                id: state.config.id.as_str(),
                name: state.config.display_name(),
                tag: state.config.short_tag(),
                insights: state.get(key),
                signed_in: state.is_signed_in(),
                can_review: state.can_review(),
                failed: state.read_failed(key),
                needs_sign_in: state.needs_sign_in,
            })
            .collect();
        let findings = mine(merge(&services, open), key);
        let resolved = mine(merge(&services, resolved), key);
        ChatReviews {
            services,
            findings,
            resolved,
        }
    }
}

/// `insights`' open findings, security first.
fn open(insights: &ChatInsights) -> Vec<&Finding> {
    insights
        .security_findings
        .iter()
        .chain(&insights.review_findings)
        .collect()
}

/// `insights`' resolved findings.
fn resolved(insights: &ChatInsights) -> Vec<&Finding> {
    insights.resolved_findings.iter().collect()
}

/// The findings of `merged` on `key`'s pull requests: another pull
/// request's are not this chat's to fix, even from a service that reports
/// the whole repository.
fn mine<'a>(merged: Vec<MergedFinding<'a>>, key: &InsightsKey) -> Vec<MergedFinding<'a>> {
    merged
        .into_iter()
        .filter(|m| belongs_to(m.finding, key))
        .collect()
}

/// Whether `finding` is on one of `key`'s pull requests.
fn belongs_to(finding: &Finding, key: &InsightsKey) -> bool {
    let Some(number) = finding.pr_number else {
        return false;
    };
    key.pulls.iter().any(|(repo, pull)| {
        *pull == number
            && finding
                .repository
                .as_deref()
                .is_none_or(|r| r.eq_ignore_ascii_case(repo))
    })
}

/// The findings `pick` takes from each of `services`, deduplicated by
/// location and kind, sorted P0 first with security findings leading each
/// tier.
fn merge<'a>(
    services: &[ServiceView<'a>],
    pick: fn(&'a ChatInsights) -> Vec<&'a Finding>,
) -> Vec<MergedFinding<'a>> {
    let mut merged: Vec<MergedFinding<'a>> = Vec::new();
    for service in services {
        let Some(insights) = service.insights else {
            continue;
        };
        for finding in pick(insights) {
            // The same place in the same pull request, of the same kind.
            let same = merged.iter_mut().find(|m| {
                !m.services.contains(&service.id)
                    && finding.file_path.is_some()
                    && (finding.line_start.is_some() || finding.title == m.finding.title)
                    && m.finding.file_path == finding.file_path
                    && m.finding.line_start == finding.line_start
                    && m.finding.repository == finding.repository
                    && m.finding.pr_number == finding.pr_number
                    && m.finding.is_security() == finding.is_security()
            });
            match same {
                Some(existing) => {
                    existing.services.push(service.id);
                    existing.tags.push(service.tag.clone());
                    existing.names.push(service.name);
                    // The more severe report speaks for both.
                    if finding.severity < existing.finding.severity {
                        existing.finding = finding;
                        existing.service = service.id;
                    }
                }
                None => merged.push(MergedFinding {
                    finding,
                    service: service.id,
                    tags: vec![service.tag.clone()],
                    names: vec![service.name],
                    services: vec![service.id],
                }),
            }
        }
    }
    merged.sort_by(|a, b| {
        let (a, b) = (a.finding, b.finding);
        a.severity
            .cmp(&b.severity)
            .then_with(|| b.is_security().cmp(&a.is_security()))
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    merged
}
