//! Finds a changed file by the words of its path, in place of the tree while there are any.

use components::{FileNavHighlight, NavPlace};
use gpui::{AnyElement, App, Context, Window, prelude::*};

use super::super::{OpenMatch, ReadingView};

impl ReadingView {
    fn query(&self, cx: &App) -> String {
        self.find.read(cx).text().trim().to_lowercase()
    }

    pub(in crate::reading) fn is_finding(&self, cx: &App) -> bool {
        !self.query(cx).is_empty()
    }

    pub(in crate::reading) fn stop_finding(&mut self, cx: &mut Context<Self>) {
        self.find.update(cx, |input, cx| input.set_text("", cx));
    }

    /// A path matches when it has every word that's searched for.
    pub(super) fn matches(&self, cx: &App) -> Vec<usize> {
        let query = self.query(cx);
        let words: Vec<_> = query.split_whitespace().collect();
        (0..self.files.len())
            .filter(|&file| {
                let path = self.files[file].file.change.path.to_string_lossy();
                let path = path.to_lowercase();
                words.iter().all(|word| path.contains(word))
            })
            .collect()
    }

    pub(in crate::reading) fn pick(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.matches(cx).len().saturating_sub(1);
        self.list.picked = self.list.picked.saturating_add_signed(by).min(last);
        self.list.follow = true;
        cx.notify();
    }

    pub(super) fn open_match(
        &mut self,
        _: &OpenMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_finding(cx) {
            return;
        }
        if let Some(&file) = self.matches(cx).get(self.list.picked) {
            self.open_file(file, window, cx);
        }
    }

    pub(super) fn match_list(
        &mut self,
        matches: &[usize],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.list.at = None;
        let picked = self.list.picked;
        let shown = self.rows_on_screen(matches, Some(picked as f32), window, cx);
        let drawn = shown
            .clone()
            .map(|row| {
                let file = matches[row];
                let path = &self.files[file].file.change.path;
                let folder = path.parent().and_then(|folder| folder.file_name());
                self.file_row(file, cx)
                    .in_folder(folder.unwrap_or_default().to_string_lossy().into_owned())
                    .current(row == picked)
                    .into_any_element()
            })
            .collect();
        let place = NavPlace {
            row: picked as f32,
            depth: 0,
        };
        let fill = (!matches.is_empty()).then(|| FileNavHighlight::fill(place).into_any_element());
        self.list(matches.len(), shown, drawn, [fill, None], cx)
            .into_any_element()
    }
}
