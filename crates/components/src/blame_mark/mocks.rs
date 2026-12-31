use gpui::{IntoElement as _, div, prelude::*};
use strum::VariantArray;
use theme::{ActiveTheme, DensityPreset, Theme, Typeset as _, dp};

use super::{BlameMark, Changed, Recency};
use crate::{DiffRow, LineKind};

/// Runs of lines, each by someone else and older than the one before, then lines that no commit
/// has.
#[derive(IntoElement)]
struct Runs;

impl RenderOnce for Runs {
    fn render(self, _: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        const RUNS: [(&str, &str, usize); 5] = [
            ("Sam Doe", "2h", 3),
            ("Ines Vale", "3d", 1),
            ("Theo Park", "3w", 2),
            ("Noor Hale", "16w", 1),
            ("Ada Moss", "2y", 3),
        ];
        let runs = RUNS.iter().zip(Recency::VARIANTS).enumerate();
        let mut marks: Vec<_> = runs
            .flat_map(|(nth, (&(by, age, lines), &recency))| {
                (0..lines).map(move |line| {
                    let changed = Changed {
                        by: by.into(),
                        login: None,
                        age: age.into(),
                        recency,
                    };
                    BlameMark::new(Some(changed))
                        .edges(line == 0, line + 1 == lines)
                        .banded(nth % 2 == 1)
                })
            })
            .collect();
        marks.push(BlameMark::default().banded(true));
        let theme = cx.theme();
        div()
            .w(dp(420.))
            .font_family(theme.fonts.code.clone())
            .typeset(cx.density().code)
            .text_color(theme.colors.text)
            .children(marks.into_iter().enumerate().map(|(index, mark)| {
                let kind = match index {
                    4 | 10 => LineKind::Added,
                    _ => LineKind::Context,
                };
                let text = match index {
                    2 => "// A line that's too long for its row and goes on to the next one.",
                    _ => "let late = train.late_by();",
                };
                DiffRow::new(kind, Some(index + 98), text).blame(Some(mark))
            }))
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    let gallery = || {
        crate::Gallery::new("Blame mark")
            .section(
                "Each commit's lines, from today to over a year ago, and a line no commit has",
                [("", Runs.into_any_element())],
            )
            .into_any_element()
    };
    vec![
        mock::Mock::component("blame_mark", "gallery", gallery).size(500., 440.),
        mock::Mock::component("blame_mark", "light", gallery)
            .size(500., 440.)
            .with_setup(|cx| cx.set_global(Theme::tarkka_light())),
        mock::Mock::component("blame_mark", "paper_dense", gallery)
            .size(500., 380.)
            .with_setup(|cx| {
                cx.set_global(Theme::tarkka_paper());
                cx.set_global(DensityPreset::Dense.density());
            }),
    ]
}
