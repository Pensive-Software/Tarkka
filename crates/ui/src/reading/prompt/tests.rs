use super::*;

fn said(author: &str, text: &str) -> ReviewComment {
    ReviewComment {
        author: author.into(),
        text: text.into(),
    }
}

#[test]
fn a_prompt_has_each_comment_under_its_lines_and_their_code() {
    let subject = Subject::PullRequest {
        number: 418,
        title: "Hold boats for late trains".into(),
    };
    let first = [said("mira", "Is this read out?"), said("jonas", "Not yet.")];
    let second = [said("nadia", "Is a limit needed?")];
    let asked = [
        Asked {
            path: "src/hold.rs".into(),
            lines: Some("53-54".into()),
            outdated: false,
            diff: " fn announce() {\n+    let text = 1;".into(),
            comments: &first,
        },
        Asked {
            path: "src/keeper.rs".into(),
            lines: None,
            outdated: true,
            diff: "+    if full {".into(),
            comments: &second,
        },
    ];
    assert_eq!(
        prompt(&subject, true, &asked),
        "Address the review comments on pull request #418, Hold boats for late trains.\n\
         \n\
         src/hold.rs:53-54\n \
         fn announce() {\n\
         +    let text = 1;\n\
         \n\
         mira: Is this read out?\n\
         jonas: Not yet.\n\
         \n\
         ---\n\
         \n\
         src/keeper.rs (this code has changed since)\n\
         +    if full {\n\
         \n\
         nadia: Is a limit needed?"
    );
}

#[test]
fn your_own_comments_go_without_a_name() {
    let own = [said("You", "Name the pier too.")];
    let asked = [Asked {
        path: "src/hold.rs".into(),
        lines: Some("12".into()),
        outdated: false,
        diff: "+    show(hold);".into(),
        comments: &own,
    }];
    assert_eq!(
        prompt(&Subject::Uncommitted, false, &asked),
        "Address my review comments on the uncommitted changes.\n\
         \n\
         src/hold.rs:12\n\
         +    show(hold);\n\
         \n\
         Name the pier too."
    );
}
