use super::*;

fn job(log: &str) -> FailedJob {
    FailedJob {
        id: 1,
        name: "test".to_owned(),
        log: log.to_owned(),
    }
}

fn line_of(text: &str) -> String {
    format!("test\tRun cargo\t2026-12-11T07:20:40.2622057Z {text}\n")
}

#[test]
fn a_log_keeps_its_first_error_and_its_end() {
    let mut log = String::new();
    log.push_str(&line_of("Compiling thiserror v2.0.21"));
    for index in 0..5_000 {
        log.push_str(&line_of(&format!("noise {index}")));
    }
    log.push_str(&line_of(
        "\u{1b}[31merror[E0308]\u{1b}[0m: mismatched types",
    ));
    for index in 0..5_000 {
        log.push_str(&line_of(&format!("more noise {index}")));
    }
    log.push_str(&line_of("##[error]Process completed with exit code 101."));
    let text = excerpt(&log);
    assert!(
        text.contains("\nerror[E0308]: mismatched types\n"),
        "{text}"
    );
    assert!(text.ends_with("exit code 101."), "{text}");
    assert!(!text.contains("thiserror"), "{text}");
    assert!(!text.contains("2026-12-11T"), "{text}");
    assert!(text.len() <= LOG_BYTES + 10, "{}", text.len());
}

#[test]
fn a_log_cannot_close_its_block_and_splits_no_character() {
    let log = line_of(&format!("error: ``` {}", "é".repeat(200))).repeat(60);
    let text = excerpt(&log);
    assert!(!text.contains("```"), "{text}");
    assert!(text.contains("[...]"));
}

#[test]
fn network_and_runner_failures_are_not_the_code() {
    let network = job("> Could not GET 'https://repo.maven.apache.org/maven2/x.jar'.");
    let code = job("error[E0308]: mismatched types");
    assert!(not_the_code(std::slice::from_ref(&network)));
    assert!(!not_the_code(&[network, code]));
    assert!(!not_the_code(&[]));
    assert!(!not_the_code(&[job("")]));
}

#[test]
fn a_finding_loses_its_layout_and_keeps_its_code() {
    let text = clean(
        "<a href=\"\"><img alt=\"P1\" src=\"x\"></a> **Bug**\n\n\n<!-- id:3 -->\nUse `Vec<String>` if a < b.\n<details><summary>Why</summary>\nIt leaks.</details>",
        1_000,
    );
    assert_eq!(
        text,
        "**Bug**\n\nUse `Vec<String>` if a < b.\nWhy\nIt leaks."
    );
    assert_eq!(clean(&"é".repeat(40), 11), format!("{}…", "é".repeat(5)));
}

#[test]
fn a_log_leaves_out_what_actions_wraps_a_step_in() {
    let log = [
        "##[group]Run bash scripts/check-file-size.sh",
        "^[[36;1mbash scripts/check-file-size.sh^[[0m",
        "  CACHE_ON_FAILURE: false",
        "##[endgroup]",
        "##[group]Tests",
        "test a ... FAILED",
        "##[endgroup]",
        "^[[31mFAIL^[[0m: preview.rs has 1001 lines (limit 1000)",
        "##[error]Process completed with exit code 1.",
        "Post job cleanup.",
        "[command]/usr/bin/git version",
    ]
    .map(line_of)
    .concat();
    assert_eq!(
        excerpt(&log),
        "test a ... FAILED\nFAIL: preview.rs has 1001 lines (limit 1000)\n\
         ##[error]Process completed with exit code 1."
    );
}

#[test]
fn a_matrix_failing_one_way_is_told_once() {
    let pr = PullRequest {
        number: 7,
        title: String::new(),
        url: "https://github.com/org/app/pull/7".to_owned(),
        head_branch: "feat/x".to_owned(),
        base_branch: "main".to_owned(),
        head_sha: "a".repeat(40),
        cross_repository: false,
        head_owner: None,
        base_owner: None,
        review_decision: None,
        merge_state: None,
        failed_checks: Vec::new(),
        pending_checks: Vec::new(),
        cancelled_checks: Vec::new(),
        ci_state: None,
        greptile_pending: false,
        greptile: None,
    };
    let jobs = ["linux", "mac", "windows"].map(|name| FailedJob {
        name: name.to_owned(),
        ..job(&line_of(if name == "windows" {
            "error: link.exe"
        } else {
            "error: types"
        }))
    });
    let text = Brief {
        pr: &pr,
        slug: "org/app",
        approved: &pr.head_sha,
        work: &Work {
            failed_checks: vec!["linux".to_owned()],
            ..Work::default()
        },
        jobs: &jobs,
        summary: None,
        security: None,
    }
    .text();
    assert_eq!(text.matches("error: types").count(), 1, "{text}");
    assert!(text.contains("### linux, and the same in mac\n"), "{text}");
    assert!(text.contains("### windows\n"), "{text}");
}
