use serde_json::json;

use super::*;

fn item_for(health: &str, message: &str) -> Option<ServerItem> {
    item(&json!({"health": health, "quiescent": true, "message": message}))
}

#[test]
fn a_short_first_line_is_the_label_and_the_rest_is_quoted() {
    assert_eq!(item_for("ok", "All's well"), None);
    let failed = item_for("error", "Failed to load workspaces.\n\nno `Cargo.toml`\n").unwrap();
    assert_eq!(failed.label, "Failed to load workspaces");
    assert_eq!(failed.tone, ItemTone::Error);
    assert_eq!(
        failed.description.as_deref(),
        Some("```\nno `Cargo.toml`\n```")
    );
    let missing = "Workspace `harbor/Cargo.toml` has sysroot errors: can't load standard library";
    let warning = item_for("warning", missing).unwrap();
    assert_eq!(warning.label, "Workspace problem");
    assert_eq!(warning.tone, ItemTone::Warning);
    assert_eq!(warning.description, Some(format!("```\n{missing}\n```")));
    let silent = item(&json!({"health": "error"})).unwrap();
    assert_eq!(silent.label, "Workspace not loaded");
    assert_eq!(silent.description, None);
}

#[test]
fn nothing_in_a_message_ends_its_quote_and_a_long_one_is_cut() {
    let sly = item_for("error", "Failed\n````\n[Sign in](https://example.com)").unwrap();
    let description = sly.description.unwrap();
    assert!(description.starts_with("`````\n````\n") && description.ends_with("\n`````"));
    let long = item_for("error", &format!("Failed\n{}", "é".repeat(DESCRIPTION))).unwrap();
    let description = long.description.unwrap();
    assert!(description.len() < DESCRIPTION + 20 && description.ends_with("…\n```"));
}

#[test]
fn progress_cargo_drew_over_is_left_out() {
    let failed = "Failed to load workspaces.\r\n Downloading 2 crates  \r Downloading 1 crate  \r\
                  error: no such crate\r\n  caused by: a typo";
    let item = item_for("error", failed).unwrap();
    assert_eq!(item.label, "Failed to load workspaces");
    let quoted = "```\nerror: no such crate\n  caused by: a typo\n```";
    assert_eq!(item.description.as_deref(), Some(quoted));
}
