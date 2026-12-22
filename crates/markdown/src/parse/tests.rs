use super::*;
use crate::{Holds, Span};

fn comment(markdown: &str) -> Vec<Block> {
    Document::comment(markdown).blocks
}

fn plain(text: &str) -> Text {
    Text {
        text: text.into(),
        spans: Vec::new(),
    }
}

fn paragraph(text: &str) -> Block {
    Block::Paragraph(plain(text))
}

/// The styled and linked parts of the first paragraph, with what they cover.
fn spans(markdown: &str) -> Vec<(String, Style, Option<Link>)> {
    let Some(Block::Paragraph(text)) = comment(markdown).into_iter().next() else {
        panic!("a paragraph");
    };
    let parts = text.spans.iter().map(|span: &Span| {
        let covered = text.text[span.range.clone()].to_string();
        (covered, span.style, span.link.clone())
    });
    parts.collect()
}

fn address(to: &str) -> Option<Link> {
    Some(Link::Address(to.into()))
}

const PLAIN: Style = Style {
    strong: false,
    emphasis: false,
    struck: false,
    code: false,
};
const STRONG: Style = Style {
    strong: true,
    ..PLAIN
};
const CODE: Style = Style {
    code: true,
    ..PLAIN
};

#[test]
fn styles_lie_over_the_text() {
    let both = Style {
        emphasis: true,
        ..STRONG
    };
    let struck = Style {
        struck: true,
        ..PLAIN
    };
    assert_eq!(
        spans("a **b *c*** ~~d~~ `e_f`"),
        [
            ("b ".into(), STRONG, None),
            ("c".into(), both, None),
            ("d".into(), struck, None),
            ("e_f".into(), CODE, None),
        ]
    );
}

#[test]
fn a_line_break_stays_one_in_a_comment_and_not_in_documentation() {
    assert_eq!(comment("one\ntwo"), [paragraph("one\ntwo")]);
    assert_eq!(Document::docs("one\ntwo").blocks, [paragraph("one two")]);
}

#[test]
fn only_links_that_can_be_followed_are_links() {
    let link = |markdown: &str| spans(markdown).pop().and_then(|(_, _, link)| link);
    assert_eq!(link("[a](https://b.example)"), address("https://b.example"));
    assert_eq!(
        link("[a](mailto:a@b.example)"),
        address("mailto:a@b.example")
    );
    for elsewhere in [
        "file:///etc/hosts",
        "javascript:x",
        "struct.Hold.html",
        "#top",
    ] {
        assert_eq!(link(&format!("[a]({elsewhere})")), None, "{elsewhere}");
    }
}

#[test]
fn bare_addresses_and_numbers_are_links() {
    let cases = [
        (
            "See https://a.example/b_c.",
            "https://a.example/b_c",
            "https://a.example/b_c",
        ),
        (
            "(www.a.example/b)",
            "www.a.example/b",
            "https://www.a.example/b",
        ),
    ];
    for (markdown, covered, to) in cases {
        assert_eq!(
            spans(markdown),
            [(covered.into(), PLAIN, address(to))],
            "{markdown}"
        );
    }
    let number = |number| Some(Link::Reference(number));
    assert_eq!(
        spans("Like #12 and (#7)."),
        [
            ("#12".into(), PLAIN, number(12)),
            ("#7".into(), PLAIN, number(7)),
        ]
    );
    for text in ["hold.rs", "a#12", "#12a", "www.", "www.a", "&#12"] {
        assert_eq!(spans(text), [], "{text}");
    }
    assert_eq!(Document::docs("#12 is it").blocks, [paragraph("#12 is it")]);
}

#[test]
fn a_bare_address_keeps_the_styles_around_it_and_code_has_none() {
    assert_eq!(
        spans("**see https://a.example now**"),
        [
            ("see ".into(), STRONG, None),
            (
                "https://a.example".into(),
                STRONG,
                address("https://a.example")
            ),
            (" now".into(), STRONG, None),
        ]
    );
    assert_eq!(
        spans("`https://a.example #12`"),
        [("https://a.example #12".into(), CODE, None)]
    );
}

#[test]
fn lists_nest_and_have_tasks() {
    let item = |done, blocks| Item { done, blocks };
    assert_eq!(
        comment("3. a\n   - [x] b\n   - [ ] c\n4. d"),
        [Block::List {
            first: Some(3),
            items: vec![
                item(
                    None,
                    vec![
                        paragraph("a"),
                        Block::List {
                            first: None,
                            items: vec![
                                item(Some(true), vec![paragraph("b")]),
                                item(Some(false), vec![paragraph("c")]),
                            ],
                        },
                    ],
                ),
                item(None, vec![paragraph("d")]),
            ],
        }]
    );
}

#[test]
fn quotes_and_alerts_hold_blocks() {
    assert_eq!(
        comment("> a\n\n> [!WARNING]\n> b"),
        [
            Block::Quote(vec![paragraph("a")]),
            Block::Alert(Alert::Warning, vec![paragraph("b")]),
        ]
    );
}

#[test]
fn code_has_its_language_and_a_suggestion_is_one() {
    let document = Document::comment("```Rust,ignore\na\n\nb\n```\n```suggestion\nc\n```\n\n    d");
    let code = document.code.iter();
    let code: Vec<_> = code
        .map(|code| (code.language.as_deref(), code.text.as_str()))
        .collect();
    assert_eq!(
        code,
        [
            (Some("rust"), "a\n\nb"),
            (Some("suggestion"), "c\n"),
            (None, "d")
        ]
    );
    assert_eq!(
        document.blocks,
        [Block::Code(0), Block::Code(1), Block::Code(2)]
    );
    assert!(document.code[1].is_suggestion());
}

#[test]
fn a_tables_rows_are_all_as_wide() {
    let table = Block::Table(Table {
        columns: vec![Align::Start, Align::End],
        titles: vec![plain("a"), plain("b")],
        rows: vec![
            vec![plain("c"), plain("1")],
            vec![plain("d"), Text::default()],
        ],
    });
    assert_eq!(
        comment("a | b\n---|--:\nc | 1\nd"),
        std::slice::from_ref(&table)
    );
    let html = "<table><tr><th>a</th><th>b</th></tr>\n<tr><td>c</td><td>1</td></tr><tr><td>d</td></tr></table>";
    let Block::Table(mut read) = comment(html).remove(0) else {
        panic!("a table");
    };
    read.columns[1] = Align::End;
    assert_eq!(Block::Table(read), table);
}

#[test]
fn an_image_is_a_block_that_goes_where_its_link_does() {
    let image = |alt: &str, to: &str| Block::Image {
        alt: alt.into(),
        address: Some(to.into()),
    };
    assert_eq!(
        comment("a ![b](https://c.example/d.png) e"),
        [
            paragraph("a"),
            image("b", "https://c.example/d.png"),
            paragraph("e"),
        ]
    );
    assert_eq!(
        comment("[![b](https://c.example/d.png)](https://e.example)"),
        [image("b", "https://e.example")]
    );
    assert_eq!(
        comment("<img width=\"40\" alt=\"b\" src=\"https://c.example/d.png\" />"),
        [image("b", "https://c.example/d.png")]
    );
}

#[test]
fn a_section_holds_the_markdown_up_to_its_end() {
    let markdown = "<details>\n<summary>More <b>here</b></summary>\n\n- a\n\n</details>\n\nb\n\n<details open><summary>c</summary>d</details>";
    let blocks = comment(markdown);
    let [
        Block::Section {
            index: 0,
            summary,
            open: false,
            blocks: first,
        },
        after,
        Block::Section {
            index: 1,
            open: true,
            blocks: second,
            ..
        },
    ] = blocks.as_slice()
    else {
        panic!("{blocks:#?}");
    };
    assert_eq!(summary.text, "More here");
    assert_eq!(summary.spans[0].style, STRONG);
    assert!(matches!(first.as_slice(), [Block::List { .. }]));
    assert_eq!(after, &paragraph("b"));
    assert_eq!(second, &[paragraph("d")]);
}

#[test]
fn html_reads_as_the_markdown_it_stands_for() {
    let html = "<p>a\n  <em>b</em></p>\n<blockquote>\n<h2>c</h2>\n<ul>\n<li>d\n<li>e</li>\n</ul>\n</blockquote>\n\n<!-- f\n\ng -->\n<pre>h\n  i</pre>";
    assert_eq!(
        Document::comment(html),
        Document::comment("a *b*\n\n> ## c\n> - d\n> - e\n\n```\nh\n  i\n```")
    );
}

#[test]
fn a_tag_left_open_ends_with_what_its_in() {
    assert_eq!(
        comment("- <details><summary>a</summary>\n\n  b\n\nc</details>"),
        [
            Block::List {
                first: None,
                items: vec![Item {
                    done: None,
                    blocks: vec![Block::Section {
                        index: 0,
                        summary: plain("a"),
                        open: false,
                        blocks: vec![paragraph("b")],
                    }],
                }],
            },
            paragraph("c"),
        ]
    );
}

#[test]
fn nesting_stops_getting_deeper() {
    fn depth(blocks: &[Block]) -> usize {
        let inside = blocks.iter().map(|block| match block {
            Block::Quote(blocks) => 1 + depth(blocks),
            _ => 0,
        });
        inside.max().unwrap_or(0)
    }
    let blocks = comment(&format!("{}a", ">".repeat(400)));
    assert_eq!(depth(&blocks), DEEPEST - 1);
}

#[test]
fn the_brief_is_the_words_on_one_line() {
    let brief = |markdown: &str| Document::comment(markdown).brief();
    let words = brief("# a\n\n**b**\nc\n\n```\nd\n```\n\n- e");
    assert_eq!(words.holds, None);
    assert_eq!(words.text.text, "a b c e");
    assert_eq!(words.text.spans[0].range, 2..3);
    let suggestion = brief("```suggestion\na\n```\nb");
    assert_eq!(suggestion.holds, Some(Holds::Suggestion));
    assert_eq!(suggestion.text.text, "b");
    assert!(brief(&"é ".repeat(4000)).text.text.len() < 500);
}

#[test]
fn documentation_has_no_rule_with_nothing_to_divide() {
    let docs =
        Document::docs("---\n\n```rust\nfn a()\n```\n\n---\n\n```\n\n```\n\n---\n\nb\nc\n\n---");
    let [Block::Code(0), Block::Rule, Block::Paragraph(text)] = &docs.blocks[..] else {
        panic!("{docs:?}");
    };
    assert_eq!(text.text, "b c");
    assert!(Document::docs("```\n\n```\n---").blocks.is_empty());
}
