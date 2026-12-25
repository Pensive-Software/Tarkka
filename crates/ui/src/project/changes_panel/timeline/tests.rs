use model::fixtures;

use super::*;

#[test]
fn hidden_merges_leave_the_timeline_and_origin_stays_where_pushed_work_starts() {
    let mut changes = fixtures::changes();
    // A pushed merge of the base, under the unpushed commits.
    let mut merge = changes.commits[2].clone();
    (merge.sha, merge.merge) = ("9c4e1a7".into(), true);
    changes.commits.insert(2, merge);
    let changes = Arc::new(changes);
    let rows = |merges| -> Vec<SharedString> {
        let inputs = TimelineInputs {
            changes: changes.clone(),
            branch: None,
            discarded: Vec::new(),
            amended: None,
            merges,
            layout: FileLayout::Flat,
            reading: None,
            toggled: HashMap::new(),
            uncommitted_open: false,
            earlier_expanded: true,
            open_commit: None,
        };
        let items = timeline_items(&changes, &inputs);
        let rows = items.into_iter().filter_map(|item| match item {
            Item::Origin => Some("origin".into()),
            Item::Commit { sha, .. } => Some(sha),
            _ => None,
        });
        rows.collect()
    };
    let is_merge = |sha: &SharedString| changes.commit(sha).is_some_and(|it| it.merge);
    let shown = rows(true);
    assert_eq!(shown[2..4], ["origin", "9c4e1a7"]);
    let mut without = shown;
    without.retain(|sha| !is_merge(sha));
    assert_eq!(rows(false), without);
}
