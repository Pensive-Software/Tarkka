//! Finds a changed file by the words of its path, in place of the tree while there are any.

use gpui::{AnyElement, App, Context, Window, prelude::*};

use super::super::{OpenMatch, ReadingView};
use crate::changed_files::Entry;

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
        let picked = self.list.picked.min(matches.len().saturating_sub(1));
        let found = matches.iter().map(|&index| {
            let folder = self.files[index].file.change.path.parent();
            let folder = folder.and_then(|folder| folder.file_name());
            Entry::File {
                index,
                depth: 0,
                place: folder.map(|folder| folder.to_string_lossy().into_owned().into()),
            }
        });
        let rows: Vec<_> = found.collect();
        let shown = self.rows_on_screen(&rows, Some(picked as f32), window, cx);
        let drawn = rows[shown.clone()]
            .iter()
            .map(|row| self.list_row(row, matches[picked], cx).into_any_element())
            .collect();
        self.list(rows.len(), shown, drawn, [None, None], cx)
            .into_any_element()
    }
}
