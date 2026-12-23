use super::*;

const PATH: &str = "a.rs";

fn file(new: &str, commented: bool) -> SavedFile {
    let texts = Texts {
        old: "one\n".into(),
        new: new.into(),
    };
    SavedFile {
        path: PATH.into(),
        id: texts.id(),
        changed: 1,
        read: Vec::new(),
        texts: commented.then_some(texts),
    }
}

fn comment(text: &str) -> SavedComment {
    SavedComment {
        path: PATH.into(),
        place: SavedPlace::Lines {
            lines: vec![DiffLine::New(0)],
            diff: "+two\n".into(),
        },
        text: text.into(),
        included: true,
    }
}

fn texts_of(review: &SavedReview) -> Vec<&str> {
    let comments = review.comments.iter();
    comments.map(|comment| comment.text.as_str()).collect()
}

#[test]
fn a_comment_another_window_wrote_stays_and_one_deleted_here_doesn_t() {
    let saved = SavedReview {
        comments: vec![comment("deleted here"), comment("from the other window")],
        files: vec![file("two\n", true)],
    };
    let mut review = SavedReview {
        comments: vec![comment("new here")],
        files: vec![file("two\n", true)],
    };
    review.take_others(saved, &[comment("deleted here")]);
    assert_eq!(texts_of(&review), ["new here", "from the other window"]);
}

/// As when both windows had it from before, and followed its lines to where they are now.
#[test]
fn a_comment_another_window_moved_the_same_way_isn_t_there_twice() {
    let mut review = SavedReview {
        comments: vec![comment("in both")],
        files: vec![file("two\n", true)],
    };
    review.take_others(review.clone(), &[]);
    assert_eq!(texts_of(&review), ["in both"]);
}

/// Without its file's texts, it couldn't be put back on its lines.
#[test]
fn a_comment_another_window_wrote_brings_the_texts_of_its_file() {
    for here in [Vec::new(), vec![file("two\n", false)]] {
        let saved = SavedReview {
            comments: vec![comment("other")],
            files: vec![file("two\n", true)],
        };
        let mut review = SavedReview {
            comments: Vec::new(),
            files: here,
        };
        review.take_others(saved, &[]);
        assert_eq!(review.comments, [comment("other")]);
        assert_eq!(review.files, [file("two\n", true)]);
    }
}

#[test]
fn a_comment_another_window_wrote_on_other_texts_is_on_old_code() {
    let saved = SavedReview {
        comments: vec![comment("other")],
        files: vec![file("two\n", true)],
    };
    let mut review = SavedReview {
        comments: Vec::new(),
        files: vec![file("three\n", true)],
    };
    review.take_others(saved, &[]);
    let place = &review.comments[0].place;
    assert_eq!(*place, SavedPlace::Outdated("+two\n".into()));
    assert_eq!(review.files, [file("three\n", true)]);
}
