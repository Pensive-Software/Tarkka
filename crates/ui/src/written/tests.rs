use super::*;

/// The lines a comment's suggestion shows: what kind each is, its number, its text and the words
/// marked in it.
fn lines(replaced: &str, suggestion: &str) -> Vec<(LineKind, usize, String, Vec<String>)> {
    let fence = format!("```suggestion\n{suggestion}```");
    let mut written = Written::new(Document::comment(&fence));
    written.compare(Some(&Replaced {
        text: replaced.into(),
        first: 10,
    }));
    let lines = written.look[0].lines.iter().map(|line| {
        let changed = line.changed.iter();
        (
            line.kind,
            line.number.unwrap(),
            line.text.to_string(),
            changed
                .map(|range| line.text[range.clone()].to_string())
                .collect(),
        )
    });
    lines.collect()
}

#[test]
fn a_suggestion_shows_what_it_changes_and_what_it_keeps() {
    use LineKind::{Added, Context, Removed};
    let none = Vec::new;
    assert_eq!(
        lines(
            "let a = 1;\nlet b = 2;\n",
            "let a = 1;\nlet b = 3;\nlet c;\n"
        ),
        [
            (Context, 10, "let a = 1;".into(), none()),
            (Removed, 11, "let b = 2;".into(), none()),
            (Added, 11, "let b = 3;".into(), none()),
            (Added, 12, "let c;".into(), none()),
        ]
    );
    assert_eq!(
        lines("let b = 2;\n", "let b = 3;\n"),
        [
            (Removed, 10, "let b = 2;".into(), vec!["2".into()]),
            (Added, 10, "let b = 3;".into(), vec!["3".into()]),
        ]
    );
}

#[test]
fn an_empty_suggestion_takes_the_lines_out_and_a_blank_one_leaves_a_line() {
    let kinds = |suggestion| -> Vec<_> {
        let lines = lines("drop(a);\n", suggestion).into_iter();
        lines.map(|(kind, _, text, _)| (kind, text)).collect()
    };
    let removed = (LineKind::Removed, "drop(a);".to_string());
    assert_eq!(kinds(""), std::slice::from_ref(&removed));
    assert_eq!(kinds("\n"), [removed, (LineKind::Added, String::new())]);
}

#[test]
fn both_sides_of_a_suggestion_are_colored_as_their_own_code() {
    let mut written = Written::new(Document::comment(
        "```suggestion\nfinal b = \"three\";\n```\n```java\nfinal c;\n```",
    ));
    written.compare(Some(&Replaced {
        text: "final b = 2;\n".into(),
        first: 10,
    }));
    let color = written.coloring(Some("src/Pier.java".into())).unwrap();
    let looks = color();
    let keywords = |text: &str, colors: &Colored| -> Vec<String> {
        let syntax = theme::Theme::tarkka_dark().colors.syntax;
        let keywords = colors
            .iter()
            .filter(|(_, role)| role(&syntax) == syntax.keyword);
        keywords
            .map(|(range, _)| text[range.clone()].to_string())
            .collect()
    };
    for line in &looks[0].lines {
        assert_eq!(
            keywords(&line.text, &line.colors),
            ["final"],
            "{}",
            line.text
        );
    }
    assert_eq!(keywords("final c;", &looks[1].colors), ["final"]);
}
