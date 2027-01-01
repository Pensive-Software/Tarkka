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

/// `image` with no words after it.
fn only(image: Image) -> Block {
    Block::Images(vec![image], Text::default())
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
    let to = "https://a.example/b_c?d=#1";
    assert_eq!(
        spans(&format!("(See {to}).")),
        [(to.into(), PLAIN, address(to))]
    );
    let number = |number| Some(Link::Reference(number));
    assert_eq!(
        spans("Like #12 and (#7)."),
        [
            ("#12".into(), PLAIN, number(12)),
            ("#7".into(), PLAIN, number(7)),
        ]
    );
    for text in ["hold.rs", "a#12", "#12a", "&#12"] {
        assert_eq!(spans(text), [], "{text}");
    }
    assert_eq!(Document::docs("#12 is it").blocks, [paragraph("#12 is it")]);
}

#[test]
fn a_number_leads_to_its_page_in_a_known_repository() {
    let read = Document::comment_in("Like #12.", "https://a.example/issues/");
    let linked = Document::comment("Like [#12](https://a.example/issues/12).");
    assert_eq!(read, linked);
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
fn emoji_show_for_their_names_as_on_github() {
    for (markdown, shown) in [
        (":tada: a :+1:, :white_check_mark:b", "🎉 a 👍, ✅b"),
        (":tada::rocket:", "🎉🚀"),
        ("a\n:tada: **b**:tada:", "a\n🎉 b🎉"),
        ("[:tada: a](https://b.example/:tada:)", "🎉 a"),
        ("<p>:tada: a</p>", "🎉 a"),
        (
            "https://a.example/:tada:/b :tada:",
            "https://a.example/:tada:/b 🎉",
        ),
    ] {
        let Some(Block::Paragraph(text)) = comment(markdown).pop() else {
            panic!("{markdown}: a paragraph");
        };
        assert_eq!(text.text, shown, "{markdown}");
    }
    for typed in [
        "`:tada:`",
        "<kbd>:tada:</kbd>",
        "<https://a.example/:tada:>",
        ":shipit: :nope: :TADA: : ::",
        "10:30:45 1:100:2 std::fmt::Debug std::key::Value a:key:b",
    ] {
        let shown = Document::comment(typed).brief().text.text;
        assert!(shown.is_ascii(), "{typed}: {shown}");
    }
    assert_eq!(Document::comment("```\n:tada:\n```").code[0].text, ":tada:");
    assert_eq!(Document::docs(":tada:").blocks, [paragraph(":tada:")]);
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
    assert_eq!(
        comment("a | b\n---|--:\nc | 1\nd"),
        [Block::Table(Table {
            columns: vec![Align::Start, Align::End],
            titles: vec![vec![paragraph("a")], vec![paragraph("b")]],
            rows: vec![
                vec![vec![paragraph("c")], vec![paragraph("1")]],
                vec![vec![paragraph("d")], vec![]],
            ],
        })]
    );
}

#[test]
fn an_image_goes_where_its_link_does() {
    let source = Some("https://c.example/d.png".to_string());
    let image = |to: &str| Image {
        alt: "b".into(),
        source: source.clone(),
        address: Some(to.into()),
        ..Image::default()
    };
    assert_eq!(
        comment("![b](https://c.example/d.png)"),
        [only(image("https://c.example/d.png"))]
    );
    assert_eq!(
        comment("[![b](https://c.example/d.png)](https://e.example)"),
        [only(image("https://e.example"))]
    );
    assert_eq!(
        comment("<img width=\"40\" height=\"50%\" alt=\"b\" src=\"https://c.example/d.png\" />"),
        [only(Image {
            width: Some(40),
            ..image("https://c.example/d.png")
        })]
    );
}

#[test]
fn the_words_after_an_image_are_on_its_line() {
    let image = "![b](https://c.example/d.png)";
    let source = "https://c.example/d.png";
    let html = format!("<img src=\"{source}\" alt=\"b\">");
    let images = |count, words: &str| {
        let image = Document::comment(image).images()[0].clone();
        Block::Images(vec![image; count], plain(words))
    };
    for (markdown, blocks) in [
        // Badges, and a title after them.
        (format!("{image} {image}{image}"), vec![images(3, "")]),
        (format!("{html}\n  {html} a"), vec![images(2, "a")]),
        (format!("<p>\n{html}\n{html}\n</p>"), vec![images(2, "")]),
        // Each line starts anew.
        (
            format!("{image} a\nb\n{image}\n{image}<br>c"),
            vec![
                images(1, "a"),
                paragraph("b"),
                images(1, ""),
                images(1, ""),
                paragraph("c"),
            ],
        ),
        // One in a sentence starts a line too.
        (
            format!("a {image} b {image}"),
            vec![paragraph("a"), images(1, "b"), images(1, "")],
        ),
        (
            format!("## {image} a"),
            vec![images(1, ""), Block::Heading(2, plain("a"))],
        ),
        (
            format!("<h2>{html} a<br>b</h2>"),
            vec![images(1, ""), Block::Heading(2, plain("a\nb"))],
        ),
        (
            format!("{image} a\nb\n==="),
            vec![images(1, ""), Block::Heading(1, plain("a\nb"))],
        ),
        // So does what's after HTML.
        (
            format!("{html}\n\na\n\n<a href=\"{source}\">{html}</a>\n\n{html}\n\nb"),
            vec![
                images(1, ""),
                paragraph("a"),
                images(1, ""),
                images(1, ""),
                paragraph("b"),
            ],
        ),
        (
            "<div>a</div>b\n\nc".into(),
            ["a", "b", "c"].map(paragraph).into(),
        ),
        // A comment isn't shown, so it ends nothing.
        (
            "- a\n  <!-- b -->\n  c".into(),
            vec![Block::List {
                first: None,
                items: vec![Item {
                    done: None,
                    blocks: vec![paragraph("a c")],
                }],
            }],
        ),
        (
            format!("- {image} a\n\nb"),
            vec![
                Block::List {
                    first: None,
                    items: vec![Item {
                        done: None,
                        blocks: vec![images(1, "a")],
                    }],
                },
                paragraph("b"),
            ],
        ),
    ] {
        assert_eq!(comment(&markdown), blocks, "{markdown}");
    }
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
fn a_sections_title_may_be_a_heading_or_paragraphs() {
    for (summary, title) in [
        ("<h3>a <b>b</b></h3>", "a b"),
        ("\n  <p>a</p>\n  <p>b</p>\n", "a\nb"),
        ("\n\n### a\n\n", "a"),
        ("\n\na\n\n", "a"),
    ] {
        let markdown = format!("<details><summary>{summary}</summary>\n\nc\n\n</details>\n\nd");
        let blocks = comment(&markdown);
        let [
            Block::Section {
                summary, blocks, ..
            },
            after,
        ] = blocks.as_slice()
        else {
            panic!("{markdown}: {blocks:#?}");
        };
        assert_eq!(summary.text, title, "{markdown}");
        assert_eq!(blocks, &[paragraph("c")], "{markdown}");
        assert_eq!(after, &paragraph("d"), "{markdown}");
    }
}

#[test]
fn a_sections_other_titles_are_in_its_content() {
    for html in [
        "<details><summary>a</summary><summary>b</summary>c</details>",
        "<details><summary>a<summary>b</summary>c</details>",
    ] {
        assert_eq!(
            comment(html),
            [Block::Section {
                index: 0,
                summary: plain("a"),
                open: false,
                blocks: vec![paragraph("b"), paragraph("c")],
            }],
            "{html}"
        );
    }
}

#[test]
fn characters_are_named_in_html_as_they_are_in_markdown() {
    for text in [
        "a &mdash; b &rarr; c&hellip; &copy; &#8217;&#x2019;",
        "&lt;b&gt; &amp;lt; &amp;amp;",
        "a&nbsp;&nbsp;b",
        "R&D; &; &nope; &#; &a b; &",
    ] {
        assert_eq!(comment(&format!("<p>{text}</p>")), comment(text), "{text}");
    }
    let image = "<img src=\"https://a.example/?b=1&amp;c=2\" alt=\"d &mdash; e\">";
    assert_eq!(
        comment(image),
        [only(Image {
            alt: "d — e".into(),
            source: Some("https://a.example/?b=1&c=2".into()),
            address: Some("https://a.example/?b=1&c=2".into()),
            ..Image::default()
        })]
    );
}

#[test]
fn html_reads_as_the_markdown_it_stands_for() {
    let html = "<p>a\n  <em>b</em></p>\n\n<!-- c\n\nd -->\n<h2>e<br>f &lt;g</h2>";
    assert_eq!(comment(html), comment("a *b*\n\n## e<br>f \\<g"));
}

#[test]
fn html_lists_read_as_markdown_ones() {
    let nested = "- a\n  1. b\n  2. c\n- d";
    for (html, markdown) in [
        (
            "<ul>\n<li>a <sup>b</sup>\n  c</li>\n<li>d</li>\n</ul>",
            "- a b c\n- d",
        ),
        ("<ol start=\"3\"><li>a</li><li>b</li></ol>", "3. a\n4. b"),
        ("<ul><li><p>a</p><p>b</p></li></ul>", "- a\n\n  b"),
        (
            "<ul><li>a<ol><li>b</li><li>c</li></ol></li><li>d</li></ul>",
            nested,
        ),
        // The end of an item may be left out, and a list may sit between items.
        ("<ul><li>a<ol><li>b<li>c</ol><li>d</ul>", nested),
        (
            "<ul><li>a</li><ol><li>b</li><li>c</li></ol><li>d</li></ul>",
            nested,
        ),
        // Markdown goes on inside after an empty line.
        (
            "<ul>\n<li>\n\na\n\n1. b\n2. c\n\n</li>\n<li>d</li>\n</ul>",
            nested,
        ),
    ] {
        let after = "\n\ne";
        let read = comment(&format!("{html}{after}"));
        assert_eq!(read, comment(&format!("{markdown}{after}")), "{html}");
    }
}

#[test]
fn list_tags_out_of_place_lose_no_text() {
    for (html, markdown) in [
        ("<li>a</li></ul><li>b</li>\n\nc", "a\n\nb\n\nc"),
        ("<ul>a<li>b</li></ul>", "a\n\n- b"),
        ("<ul></ul>a", "a"),
        ("- </li></ul>a\n- <ul><li>b\n\nc", "- a\n- - b\n\nc"),
        (
            "<details><ul><li>a</details>\n\nb",
            "<details>\n\n- a\n\n</details>\n\nb",
        ),
    ] {
        assert_eq!(comment(html), comment(markdown), "{html}");
    }
    let Block::Table(table) = comment("| a |\n|---|\n| <li>b</li><li>c</li> |").remove(0) else {
        panic!("a table");
    };
    assert_eq!(table.rows, [[[paragraph("b\nc")]]]);
}

#[test]
fn preformatted_html_is_code() {
    for (html, language, text) in [
        (
            "<pre>\na\n  b &lt;c\n\n<b>d</b><br>e\n</pre>",
            None,
            "a\n  b <c\n\nd\ne",
        ),
        (
            "<pre lang=\"Rust\"><code>a\nb</code></pre>",
            Some("rust"),
            "a\nb",
        ),
        (
            "<pre><code class=\"x language-sh\">a</code></pre>",
            Some("sh"),
            "a",
        ),
        ("<pre>\r\na\r\n\r\nb\r\n</pre>", None, "a\n\nb"),
        // Only a fence can suggest a change.
        ("<pre lang=\"suggestion\">a</pre>", None, "a"),
        // Markdown reads what follows an empty line when another tag came first.
        (
            "<div>\n<pre>\na\n\nb\nc\n\n# d\n</pre>\n</div>",
            None,
            "a\n\nb\nc\n\nd",
        ),
    ] {
        let document = Document::docs(&format!("{html}\n\nafter"));
        assert_eq!(
            document.blocks,
            [Block::Code(0), paragraph("after")],
            "{html}"
        );
        let code = &document.code[0];
        assert_eq!(
            (code.language.as_deref(), code.text.as_str()),
            (language, text)
        );
    }
}

#[test]
fn html_quotes_read_as_markdown_ones() {
    for (html, markdown) in [
        ("<blockquote>a\n  <b>b</b></blockquote>", "> a **b**"),
        (
            "<blockquote><p>a</p><ul><li>b</li></ul><pre>c\nd</pre></blockquote>",
            "> a\n>\n> - b\n>\n> ```\n> c\n> d\n> ```",
        ),
        (
            "<blockquote>a<blockquote>b</blockquote>c</blockquote>",
            "> a\n>\n> > b\n>\n> c",
        ),
        ("<ul><li><blockquote>a</blockquote></li></ul>", "- > a"),
        // Markdown goes on inside after an empty line.
        ("<blockquote>\n\n1. a\n\n</blockquote>", "> 1. a"),
        // What's left open in a quote ends with it.
        (
            "<blockquote><ul><li><pre>a</blockquote>",
            "> - ```\n>   a\n>   ```",
        ),
        ("a</blockquote>", "a"),
    ] {
        let after = "\n\ne";
        let read = Document::comment(&format!("{html}{after}"));
        let expected = Document::comment(&format!("{markdown}{after}"));
        assert_eq!(read, expected, "{html}");
    }
}

#[test]
fn the_terms_of_an_html_list_stand_out_from_what_explains_them() {
    let read = "**a**\n\nb\n\nc\n\n**d `e`**\n\n- f\n\ng";
    for html in [
        "<dl>\n<dt>a</dt>\n<dd>b</dd>\n<dd>c</dd>\n<dt>d <code>e</code></dt>\n<dd><ul><li>f</li></ul></dd>\n</dl>",
        // The ends of terms and what explains them may be left out.
        "<dl><dt>a<dd>b<dd>c<dt>d <code>e</code><dd><ul><li>f</ul></dl>",
    ] {
        assert_eq!(comment(&format!("{html}\n\ng")), comment(read), "{html}");
    }
    // A term left open ends with what it's in.
    for html in [
        "<dl><dt>a</dl>",
        "<blockquote><dt>a</blockquote>",
        "- <dt>a",
    ] {
        let after = comment(&format!("{html}\n\nb")).pop();
        assert_eq!(after, Some(paragraph("b")), "{html}");
    }
}

#[test]
fn html_tables_read_as_markdown_ones() {
    let table = "| a | b |\n|---|--:|\n| **c** | [d](https://e.example) `f` |\n| g | |";
    let last = "<td><b>c</b></td><td align=\"right\"><a href=\"https://e.example\">d</a> <code>f</code></td>";
    for html in [
        format!(
            "<table>\n<thead>\n<tr><td>a</td><td>b</td></tr>\n</thead>\n<tbody>\n<tr>{last}</tr>\n<tr><td>g</td></tr>\n</tbody>\n</table>"
        ),
        // Without the tags that may be left out.
        format!("<table><tr><th>a<th>b<tr>{last}<tr><td>g</table>"),
        // Markdown goes on inside after an empty line.
        "<table>\n<tr><th>a</th><th>b</th></tr>\n<tr><td>\n\n**c**\n\n</td><td align=\"right\">\n\n[d](https://e.example) `f`\n\n</td></tr>\n<tr><td>g</td></tr>\n</table>".into(),
    ] {
        let read = comment(&format!("{html}\n\nh"));
        assert_eq!(read, comment(&format!("{table}\n\nh")), "{html}");
    }
    let untitled = comment("<table><tr><td>a</td></tr></table>");
    assert_eq!(untitled, comment("| |\n|---|\n| a |"));
    // A title beside its row rather than above it.
    let beside = comment("<table><tr><th>a <code>b</code></th><td>c</td></tr></table>");
    assert_eq!(beside, comment("| | |\n|---|---|\n| **a `b`** | c |"));
}

/// The text of the table that `html` is, by row.
fn cells(html: &str) -> Vec<Vec<String>> {
    let blocks = comment(html);
    let [Block::Table(table)] = blocks.as_slice() else {
        panic!("{html}: {blocks:#?}");
    };
    let rows = [&table.titles].into_iter().chain(&table.rows);
    let rows = rows.filter(|row| !row.is_empty());
    let text = |cell: &TableCell| match cell.as_slice() {
        [] => String::new(),
        [Block::Paragraph(text)] => text.text.clone(),
        _ => panic!("{html}: {cell:#?}"),
    };
    rows.map(|row| row.iter().map(text).collect()).collect()
}

#[test]
fn a_cell_that_covers_several_is_in_the_first() {
    for (rows, expected) in [
        (
            "<tr><td>a<td>b<td>c<tr><td colspan=2>d<td>e",
            [["a", "b", "c"], ["d", "", "e"]].as_slice(),
        ),
        (
            "<tr><td rowspan=2>a<td>b<td rowspan=0>c<tr><td>d<tr><td>e<td>f",
            &[["a", "b", "c"], ["", "d", ""], ["e", "f", ""]],
        ),
        // One in the titles covers none of the rows under them.
        (
            "<thead><tr><th rowspan=2>a<th>b<th>c<tbody><tr><td>d<td>e<td>f",
            &[["a", "b", "c"], ["d", "e", "f"]],
        ),
    ] {
        assert_eq!(cells(&format!("<table>{rows}</table>")), expected, "{rows}");
    }
    // No other row has the columns this one covers.
    assert_eq!(cells("<table><tr><td colspan=900>a</table>"), [["a"]]);
}

#[test]
fn blocks_in_an_html_tables_cell_are_lines_of_it() {
    for (cell, text) in [
        ("<p>a</p><p>b<br>c</p>", "a\nb\nc"),
        (
            "<ol start=3><li>a<li>b<ul><li>c</ul></ol>",
            "3. a\n4. b\n• c",
        ),
        ("\n\n- [x] a\n- [ ] b\n\n", "[x] a\n[ ] b"),
        ("<pre>a\n  b\n\nc</pre>d", "a\n  b\n\nc\nd"),
        ("a<table><tr><td>b<td>c<tr><td>d</table>e", "a\nb c\nd\ne"),
        ("<details><summary>a</summary>b</details>", "a\nb"),
        ("<blockquote>a</blockquote><hr>b", "a\nb"),
    ] {
        let html = format!("<table><tr><td>{cell}</td><td>z</td></tr></table>");
        assert_eq!(cells(&html), [[text, "z"]], "{cell}");
    }
}

#[test]
fn a_tables_cell_keeps_its_images_between_its_text() {
    let image = "![b](https://a.example/b.png)";
    let tables = comment(&format!("| {image} |\n|---|\n| a {image} **c** {image} |"));
    let [Block::Table(table)] = tables.as_slice() else {
        panic!("{tables:#?}");
    };
    let block = |markdown: &str| comment(markdown).remove(0);
    assert_eq!(table.titles, [[block(image)]]);
    let cell = ["a", &format!("{image} **c**"), image].map(block);
    assert_eq!(table.rows, [[cell]]);
    assert_eq!(
        Document::comment(&format!("| a |\n|---|\n| {image} |"))
            .images()
            .len(),
        1
    );

    let image = "<img src=\"https://a.example/b.png\" alt=\"b\">";
    let html = format!(
        "<table><tr><th>{image}<tr><td><p>a</p><p align=\"center\">{image} <b>c</b></p>{image}</table>"
    );
    assert_eq!(comment(&html), tables);
}

#[test]
fn an_image_in_a_list_in_a_tables_cell_is_a_link_to_it() {
    let list = "<ul><li><img src=\"https://a.example/b.png\" alt=\"b\"></ul>";
    assert_eq!(
        comment(&format!("<table><tr><td>{list}</table>")),
        comment("| |\n|---|\n| • [b](https://a.example/b.png) |")
    );
}

#[test]
fn code_after_an_html_table_is_the_code_it_was() {
    let document =
        Document::comment("<table><tr><td><pre>a</pre><td><pre>b</table>\n\n```\nc\n```");
    assert!(matches!(
        document.blocks[..],
        [Block::Table(_), Block::Code(0)]
    ));
    assert_eq!(document.code[0].text, "c");
}

#[test]
fn what_an_html_table_has_out_of_place_loses_no_text() {
    for (html, markdown) in [
        (
            "<table><caption>a</caption>b<tr><td>c</td></tr></table>d",
            "a\n\nb\n\n| |\n|---|\n| c |\n\nd",
        ),
        ("a<tr><td>b</td></tr></table>c", "a\n\nb\n\nc"),
        ("- <table><tr><td>a\n\nb", "- | |\n  |---|\n  | a |\n\nb"),
        ("<table><tr></tr></table>a", "a"),
    ] {
        assert_eq!(comment(html), comment(markdown), "{html}");
    }
}

#[test]
fn a_table_with_too_many_empty_cells_is_paragraphs() {
    let html = format!(
        "<table><tr>{}{}</table>",
        "<td>a".repeat(1000),
        "<tr><td>b".repeat(1000)
    );
    let blocks = comment(&html);
    assert_eq!(blocks.len(), 2000);
    assert_eq!(blocks.last(), Some(&paragraph("b")));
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
    let image = brief("![b](https://c.example/d.png) a");
    assert_eq!(image.holds, Some(Holds::Image("b".into())));
    assert_eq!(image.text, plain("a"));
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

#[test]
fn a_files_lines_run_on_and_its_rules_and_front_matter_stay() {
    let front = "---\ntitle: Ferry\n---\n\n";
    let document = Document::file(&format!("{front}one\ntwo :tada: #12\n\n---\n\n---\n"));
    assert_eq!(
        document.blocks,
        [
            Block::Code(0),
            paragraph("one two 🎉 #12"),
            Block::Rule,
            Block::Rule
        ]
    );
    let Code { language, text, .. } = &document.code[0];
    assert_eq!(
        (language.as_deref(), text.trim_end()),
        (Some("yaml"), "title: Ferry")
    );
}

#[test]
fn a_file_links_to_others_and_shows_their_images() {
    let links = [
        ("docs/design.md#colors", true),
        ("../LICENSE", true),
        ("#install", true),
        ("https://harbor.example/a", true),
        ("javascript:alert(1)", false),
        ("file:///etc/passwd", false),
        ("//harbor.example/a", false),
    ];
    for (to, kept) in links {
        let document = Document::file(&format!("[a]({to})"));
        let Block::Paragraph(text) = &document.blocks[0] else {
            panic!("a paragraph");
        };
        let link = text.spans.iter().find_map(|span| span.link.clone());
        assert_eq!(link, address(to).filter(|_| kept), "{to}");
    }
    let image = Image {
        alt: "Ferry".into(),
        source: Some("assets/ferry.png".into()),
        ..Image::default()
    };
    for written in [
        "![Ferry](assets/ferry.png)",
        "<img src=\"assets/ferry.png\" alt=\"Ferry\">",
    ] {
        assert_eq!(Document::file(written).blocks, [only(image.clone())]);
    }
}
