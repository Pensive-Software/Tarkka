//! What a language server reports about a document's new side: its diagnostics, the inlay hints
//! and colors each editor shows, hovers and definitions. Three kinds of file are analyzed: an
//! uncommitted one that's on disk, in the worktree the server reads, one of a pull request, in a
//! checkout of its newest commit, and one the server supplied itself.
//!
//! Results follow edits made while they were on their way, and diagnostics, hints and colors
//! already shown follow typing, so nothing jumps or blinks while the server catches up.

use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    sync::Arc,
};

use futures::StreamExt;
use gpui::{Context, SharedString, Task};
use language::TokenSpan;
use text::{Bias, SourceStamp, TextChange, TextSnapshot};

use super::{
    Document, DocumentSide,
    syntax::{DocumentSyntax, QueryOwner, follow_spans},
};
use crate::{
    Diagnostic, FileEvent, FileKey, Hover, InlayHint, LanguageSession, Notice, Notices, Origin,
    Reply, SessionFile, Source, Stamped, SyntaxViewport,
};

/// Edits kept for results that arrive late. Older results are dropped and asked for again.
const CHANGE_HISTORY: usize = 64;

#[derive(Default)]
pub(super) struct DocumentSemantic {
    /// Whether it should be in a server at all, which a file only being read doesn't need.
    wanted: bool,
    attached: Option<Attached>,
    /// The server its project chose for each language a server analyzes, by canonical language
    /// ID, or `None` where it chose none. A language not listed uses the registry's.
    chosen: HashMap<String, Option<String>>,
    diagnostics: Vec<Diagnostic>,
    /// The latest edits, oldest first, so a result for an earlier revision can follow them.
    changes: VecDeque<TextChange>,
    hints: ViewportQueries<InlayHint>,
    tokens: ViewportQueries<TokenSpan>,
}

struct Attached {
    provider: String,
    file: Box<dyn SessionFile>,
    _events: Task<()>,
}

/// What a server reports about part of the text, which moves along with edits.
trait Follows: Sized {
    /// Moves `items` from the text before `changes` into `text`, the text after them.
    fn follow(items: &mut Vec<Self>, changes: &[TextChange], text: &TextSnapshot);

    /// Tells `syntax` a viewport's items changed, when they color what it shows.
    fn changed(_syntax: &mut DocumentSyntax) {}
}

impl Follows for InlayHint {
    /// A hint whose surroundings were replaced has nothing left to describe, so it goes.
    fn follow(hints: &mut Vec<Self>, changes: &[TextChange], _: &TextSnapshot) {
        for change in changes {
            hints.retain_mut(|hint| match change.map_point(hint.offset, Bias::After) {
                Some(offset) => {
                    hint.offset = offset;
                    true
                }
                None => false,
            });
        }
    }
}

impl Follows for TokenSpan {
    fn follow(spans: &mut Vec<Self>, changes: &[TextChange], text: &TextSnapshot) {
        *spans = follow_spans(spans, changes, text);
    }

    fn changed(syntax: &mut DocumentSyntax) {
        syntax.server_colors_changed();
    }
}

/// One editor's answer to a request about the bytes it shows.
struct ViewportQuery<T> {
    owner: QueryOwner,
    /// The bytes last asked for and the revision they were asked at, whether or not that
    /// request succeeded, so a failure isn't asked again until something changes.
    requested: Option<(Range<usize>, SourceStamp)>,
    /// In the current text, in order.
    items: Vec<T>,
    pending: Option<Task<()>>,
}

/// Each editor's answer to one kind of request.
struct ViewportQueries<T>(Vec<ViewportQuery<T>>);

impl<T> Default for ViewportQueries<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Follows> ViewportQueries<T> {
    fn get(&self, owner: &QueryOwner) -> Option<&ViewportQuery<T>> {
        self.0.iter().find(|query| query.owner == *owner)
    }

    fn get_mut(&mut self, owner: &QueryOwner) -> Option<&mut ViewportQuery<T>> {
        self.0.iter_mut().find(|query| query.owner == *owner)
    }

    /// Whether `owner` has nothing for `range` at `current`, and nothing on its way.
    fn needed(&self, owner: &QueryOwner, range: &Range<usize>, current: &SourceStamp) -> bool {
        self.get(owner).is_none_or(|query| {
            query.pending.is_none()
                && !query.requested.as_ref().is_some_and(|(asked, stamp)| {
                    stamp == current && asked.start <= range.start && range.end <= asked.end
                })
        })
    }

    fn items(&self, owner: &QueryOwner) -> &[T] {
        self.get(owner).map_or(&[], |query| &query.items)
    }

    /// Records that `owner` asked for `range` at `stamp`, with the answer on its way in `pending`.
    fn start(
        &mut self,
        owner: QueryOwner,
        range: Range<usize>,
        stamp: SourceStamp,
        pending: Task<()>,
    ) {
        self.0.retain(|query| query.owner.is_live());
        let requested = Some((range, stamp));
        match self.get_mut(&owner) {
            Some(query) => {
                query.requested = requested;
                query.pending = Some(pending);
            }
            None => self.0.push(ViewportQuery {
                owner,
                requested,
                items: Vec::new(),
                pending: Some(pending),
            }),
        }
    }

    /// Takes `owner`'s answer, which follows `changes` into `text` when they're all still known.
    fn answered(
        &mut self,
        owner: &QueryOwner,
        result: anyhow::Result<Stamped<Vec<T>>>,
        changes: Option<Vec<TextChange>>,
        text: &TextSnapshot,
    ) {
        let Some(query) = self.get_mut(owner) else {
            return;
        };
        query.pending = None;
        match (result, changes) {
            (Ok(Stamped { mut value, .. }), Some(changes)) => {
                T::follow(&mut value, &changes, text);
                query.items = value;
            }
            // Too old to follow, so ask again.
            (Ok(_), None) => query.requested = None,
            // Keep the items there are. It's asked again after the next edit.
            (Err(_), _) => {}
        }
    }

    fn follow(&mut self, changes: &[TextChange], text: &TextSnapshot) {
        for query in &mut self.0 {
            T::follow(&mut query.items, changes, text);
        }
    }

    /// Asks again on the next request, keeping what's shown until the answer.
    fn ask_again(&mut self) {
        for query in &mut self.0 {
            query.requested = None;
        }
    }

    fn clear(&mut self) {
        for query in &mut self.0 {
            query.requested = None;
            query.items.clear();
            query.pending = None;
        }
    }

    fn release(&mut self, owner: &QueryOwner) {
        self.0.retain(|query| query.owner != *owner);
    }
}

impl Document {
    /// Lets a language server analyze it, for as long as it's open.
    pub(crate) fn want_language_server(&mut self) {
        self.semantic.wanted = true;
    }

    /// The language server that should analyze this document, if one should.
    pub(crate) fn wanted_language_server(&self) -> Option<String> {
        if !self.semantic.wanted || !self.new_file.present {
            return None;
        }
        match &self.key.source {
            Source::Uncommitted | Source::Between { .. } => {}
            // Only the server that supplied it knows it, while its project still chooses it.
            Source::Supplied { server, .. } => {
                let mut chosen = self.semantic.chosen.values().flatten();
                return chosen.find(|chosen| *chosen == server.as_ref()).cloned();
            }
            Source::Commit(_) => return None,
        }
        let selection = self.source_snapshot(DocumentSide::New).language;
        match self.semantic.chosen.get(selection.language.as_str()) {
            Some(chosen) => chosen.clone(),
            None => selection.semantic,
        }
    }

    /// The newest commit of the pull request it's a file of, whose files its server analyzes in
    /// place of the worktree's.
    pub(crate) fn pull_request_commit(&self) -> Option<&SharedString> {
        match &self.key.source {
            Source::Between { to, .. } => Some(to),
            Source::Uncommitted | Source::Commit(_) | Source::Supplied { .. } => None,
        }
    }

    /// Follows its project's choice of server for each language, by canonical language ID,
    /// leaving a server it no longer wants.
    pub(crate) fn choose_language_servers(
        &mut self,
        chosen: HashMap<String, Option<String>>,
        cx: &mut Context<Self>,
    ) {
        if self.semantic.chosen != chosen {
            self.semantic.chosen = chosen;
            self.check_language_server(cx);
        }
    }

    /// The server analyzing it, by provider ID.
    pub fn language_server(&self) -> Option<&str> {
        self.semantic
            .attached
            .as_ref()
            .map(|attached| attached.provider.as_str())
    }

    /// Opens the document in `session`, the running server that `provider` names, unless it
    /// already is or shouldn't be.
    pub(crate) fn attach_language_server(
        &mut self,
        provider: &str,
        session: &Arc<dyn LanguageSession>,
        cx: &mut Context<Self>,
    ) {
        if self.wanted_language_server().as_deref() != Some(provider)
            || self.language_server() == Some(provider)
        {
            return;
        }
        self.detach_language_server(cx);
        let input = self.source_snapshot(DocumentSide::New);
        let language = input.language.language.as_str();
        let opened = match self.key.as_supplied() {
            Some(file) => session.open_supplied(file, language, input.text),
            None => session.open(&self.key.path, language, input.text),
        };
        let (file, mut events) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                let title = format!("Couldn't open {} in {provider}", self.key.path.display());
                Notices::post(Notice::failed(title, Origin::Language, &error), cx);
                return;
            }
        };
        let events = cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                let delivered = this.update(cx, |this, cx| this.language_server_event(event, cx));
                if delivered.is_err() {
                    break;
                }
            }
        });
        self.semantic.attached = Some(Attached {
            provider: provider.into(),
            file,
            _events: events,
        });
        cx.notify();
    }

    /// Closes the document in its server, and forgets what the server said about it.
    pub(crate) fn detach_language_server(&mut self, cx: &mut Context<Self>) {
        let semantic = &mut self.semantic;
        if semantic.attached.take().is_none() {
            return;
        }
        semantic.diagnostics.clear();
        semantic.hints.clear();
        semantic.tokens.clear();
        self.syntax.server_colors_changed();
        cx.notify();
    }

    /// Detaches from a server it should no longer be in, such as after the file was deleted or
    /// its language changed.
    pub(super) fn check_language_server(&mut self, cx: &mut Context<Self>) {
        if self.language_server().is_some()
            && self.wanted_language_server().as_deref() != self.language_server()
        {
            self.detach_language_server(cx);
        }
    }

    /// Follows an edit: what's shown moves with the text, and the server gets the new text.
    pub(super) fn semantic_changed(&mut self, change: &TextChange, cx: &mut Context<Self>) {
        let snapshot = self.snapshot();
        let semantic = &mut self.semantic;
        let changes = std::slice::from_ref(change);
        follow_diagnostics(&mut semantic.diagnostics, changes);
        semantic.hints.follow(changes, &snapshot);
        semantic.tokens.follow(changes, &snapshot);
        self.syntax.server_colors_changed();
        semantic.changes.push_back(change.clone());
        if semantic.changes.len() > CHANGE_HISTORY {
            semantic.changes.pop_front();
        }
        if let Some(attached) = &mut self.semantic.attached
            && let Err(error) = attached.file.change(snapshot)
        {
            let title = format!(
                "{} lost track of {}",
                attached.provider,
                self.key.path.display()
            );
            Notices::post(Notice::failed(title, Origin::Language, &error), cx);
            self.detach_language_server(cx);
        }
    }

    pub(super) fn semantic_saved(&mut self) {
        if let Some(attached) = &mut self.semantic.attached {
            // A server that missed this checks the file again on the next edit.
            attached.file.saved().ok();
        }
    }

    fn language_server_event(&mut self, event: FileEvent, cx: &mut Context<Self>) {
        match event {
            FileEvent::Diagnostics(Stamped { stamp, value }) => {
                let Some(changes) = self.changes_since(&stamp) else {
                    return;
                };
                let mut diagnostics = value;
                follow_diagnostics(&mut diagnostics, &changes);
                diagnostics.sort_by_key(|diagnostic| (diagnostic.range.start, diagnostic.severity));
                self.semantic.diagnostics = diagnostics;
            }
            FileEvent::Refresh => {
                self.semantic.hints.ask_again();
                self.semantic.tokens.ask_again();
            }
            // The session reports why it stopped once, for every file.
            FileEvent::Stopped(_) => self.detach_language_server(cx),
        }
        cx.notify();
    }

    /// The edits from `stamp` to the current text, when they're all still known.
    fn changes_since(&self, stamp: &SourceStamp) -> Option<Vec<TextChange>> {
        let current = self.text_stamp();
        if *stamp == current {
            return Some(Vec::new());
        }
        let changes = &self.semantic.changes;
        let first = changes.iter().position(|change| change.before == *stamp)?;
        Some(changes.range(first..).cloned().collect())
    }

    /// Every problem the server reports in the current text, ordered by where they start.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.semantic.diagnostics
    }

    /// Asks the server about the symbol at `offset`. Resolves to nothing when there's no server,
    /// it has nothing to say, or the text changed meanwhile.
    pub fn hover(&self, offset: usize, cx: &mut Context<Self>) -> Task<Option<Hover>> {
        self.ask(|file| file.hover(offset), cx)
    }

    /// The file the symbol at `offset` is defined in and the byte its name starts at there, when
    /// that's in the worktree, the same pull request or a file the server supplies.
    pub fn definition(
        &self,
        offset: usize,
        cx: &mut Context<Self>,
    ) -> Task<Option<(FileKey, usize)>> {
        let Some(server) = self.language_server() else {
            return Task::ready(None);
        };
        let server = SharedString::from(server.to_owned());
        let asked = self.key.source.clone();
        let answer = self.ask(|file| file.definition(offset), cx);
        cx.spawn(async move |_, _| {
            let definition = answer.await?;
            let offset = definition.offset;
            Some((definition.key(server, &asked), offset))
        })
    }

    /// The server's answer to `request`, unless the text changed while it was on its way.
    fn ask<T: 'static>(
        &self,
        request: impl FnOnce(&dyn SessionFile) -> Reply<Option<T>>,
        cx: &mut Context<Self>,
    ) -> Task<Option<T>> {
        let Some(attached) = &self.semantic.attached else {
            return Task::ready(None);
        };
        let reply = request(attached.file.as_ref());
        cx.spawn(async move |this, cx| {
            let Stamped { stamp, value } = reply.await.ok()?;
            let current = this.read_with(cx, |this, _| this.text_stamp()).ok()?;
            value.filter(|_| stamp == current)
        })
    }

    /// Whether this viewport's hints or colors for `range` are missing or out of date.
    pub fn language_server_needed(&self, viewport: &SyntaxViewport, range: &Range<usize>) -> bool {
        if self.semantic.attached.is_none() {
            return false;
        }
        let owner = QueryOwner::from(viewport);
        let current = self.text_stamp();
        let semantic = &self.semantic;
        semantic.hints.needed(&owner, range, &current)
            || semantic.tokens.needed(&owner, range, &current)
    }

    /// Asks for whichever of the hints and colors in `range` this viewport needs. They replace
    /// what it shows when they arrive. One request of each runs at a time for each viewport; ask
    /// again once it lands.
    pub fn request_viewport_analysis(
        &mut self,
        viewport: &SyntaxViewport,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) {
        let owner = QueryOwner::from(viewport);
        self.request_viewport(
            &owner,
            range.clone(),
            |semantic| &mut semantic.hints,
            |file, range| file.inlay_hints(range),
            cx,
        );
        self.request_viewport(
            &owner,
            range,
            |semantic| &mut semantic.tokens,
            |file, range| file.semantic_tokens(range),
            cx,
        );
    }

    fn request_viewport<T: Follows + 'static>(
        &mut self,
        owner: &QueryOwner,
        range: Range<usize>,
        queries: fn(&mut DocumentSemantic) -> &mut ViewportQueries<T>,
        ask: fn(&dyn SessionFile, Range<usize>) -> Reply<Vec<T>>,
        cx: &mut Context<Self>,
    ) {
        let stamp = self.text_stamp();
        if !queries(&mut self.semantic).needed(owner, &range, &stamp) {
            return;
        }
        let Some(attached) = &self.semantic.attached else {
            return;
        };
        let reply = ask(attached.file.as_ref(), range.clone());
        let answering = owner.clone();
        let pending = cx.spawn(async move |this, cx| {
            let result = reply.await;
            this.update(cx, |this, cx| {
                let changes = match &result {
                    Ok(Stamped { stamp, .. }) => this.changes_since(stamp),
                    Err(_) => None,
                };
                let text = this.snapshot();
                queries(&mut this.semantic).answered(&answering, result, changes, &text);
                T::changed(&mut this.syntax);
                cx.notify();
            })
            .ok();
        });
        queries(&mut self.semantic).start(owner.clone(), range, stamp, pending);
    }

    /// This viewport's hints, ordered by offset, including its last ones while newer are on
    /// their way.
    pub fn inlay_hints(&self, viewport: &SyntaxViewport) -> &[InlayHint] {
        self.semantic.hints.items(&QueryOwner::from(viewport))
    }

    /// This viewport's colors from the server, in order.
    pub(super) fn server_colors(&self, owner: &QueryOwner) -> &[TokenSpan] {
        self.semantic.tokens.items(owner)
    }

    pub(super) fn release_language_server_queries(&mut self, owner: &QueryOwner) {
        self.semantic.hints.release(owner);
        self.semantic.tokens.release(owner);
    }
}

fn follow_diagnostics(diagnostics: &mut [Diagnostic], changes: &[TextChange]) {
    for change in changes {
        for diagnostic in diagnostics.iter_mut() {
            diagnostic.range = change.map_range(&diagnostic.range);
        }
    }
}

#[cfg(test)]
mod tests;
