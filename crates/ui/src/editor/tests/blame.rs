use gpui::TestAppContext;
use model::{Source, fixtures::SYNTAX_SAMPLE};

use super::*;
use crate::editor::blame::{BLAME, Beside};

fn beside(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Option<Beside>> {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| editor.blame.beside.clone())
}

#[gpui::test]
async fn each_commits_lines_are_a_band_that_folding_doesnt_move(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor_on(Source::Uncommitted, SYNTAX_SAMPLE, cx).await;
    editor.update(cx, |editor, cx| {
        BLAME.set(true, cx);
        editor.set_mode(Mode::File, cx);
    });
    let whole = beside(&editor, cx);
    let lines: Vec<Beside> = whole.into_iter().flatten().collect();
    editor.read_with(cx, |editor, cx| {
        let document = editor.document.as_ref().unwrap().read(cx);
        let commit = |it: &Beside| document.line_commit(it.line.0, it.line.1).cloned();
        for pair in lines.windows(2) {
            let same = commit(&pair[0]) == commit(&pair[1]);
            assert_eq!(pair[0].banded == pair[1].banded, same);
            assert_eq!((pair[0].ends, pair[1].starts), (!same, !same));
        }
    });

    editor.update(cx, |editor, cx| {
        editor.set_mode(Mode::Changes, cx);
        // Leaves an odd number of runs folded above it.
        editor.reveal(10..11, cx);
    });
    let folded = beside(&editor, cx);
    let shown: Vec<_> = folded.iter().flatten().collect();
    assert!(!shown.is_empty() && shown.len() < lines.len());
    for it in shown {
        let unfolded = lines.iter().find(|line| line.line == it.line).unwrap();
        assert_eq!(it.banded, unfolded.banded, "{:?}", it.line);
    }
    let after_fold = folded.windows(2).filter(|pair| pair[0].is_none());
    let mut starts = after_fold.filter_map(|pair| pair[1]).map(|it| it.starts);
    assert!(
        starts.all(|starts| starts),
        "a line under a fold says whose it is"
    );
}
