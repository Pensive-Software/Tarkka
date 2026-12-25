use gpui::TestAppContext;

use super::*;

/// Latin-1, which Git merges by its lines and Tarkka can't read as text.
#[gpui::test]
fn taking_an_answer_back_brings_back_the_text_git_merged(cx: &mut TestAppContext) {
    let latin = |text: &str| Version::from_bytes([b"caf\xe9\n", text.as_bytes()].concat());
    let merged = latin("<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> side\nadded by theirs\n");
    let mut file = BinaryFile::new(BinaryConflict {
        ours: latin("ours\n"),
        theirs: latin("theirs\nadded by theirs\n"),
        on_disk: merged.clone(),
    });
    for side in [ConflictSide::Theirs, ConflictSide::Ours] {
        cx.update(|cx| file.take(side, cx));
        assert_eq!(file.before(), merged);
    }
}
