---
name: audit-mocks
description: Find mocks that show nothing another mock doesn't, sit in the wrong place, or are missing for a state that matters. Use on the mocks a branch adds, or on any subject's mocks when asked.
disable-model-invocation: true
---

# audit-mocks

A mock is worth keeping when a person would notice its state looking wrong, and no other mock would show them. Most
cases come down to one question: which other picture already shows this?

## Scope

Audit the mocks named in the request. If none are named, audit the mocks the current branch adds or changes compared to
its base.

Leave out a mock named `working_demo`. It's there to be clicked through in front of people, so its picture is allowed to
show nothing new.

## Look first

Run `cargo mocks <subject>/` and open the subject's atlas, `target/mocks/<subject>.png` and any `-2`, `-3` pages after
it. Then read each mock's set-up beside its picture. In the atlas of a window's mocks, a notice or a button's state is
too small to see, so crop the part that differs out of each full-size PNG and look at the crops side by side.

## Judge each mock

1. **Does it show a state that matters?** Keep empty, loading, error and a typical case, and any state that changes the
   layout or what the view offers. Drop one whose picture nobody would check.
2. **Does another mock already show it?** Compare across subjects too: `root` and `project` both draw the whole window.
   - A window mock that differs from another only in one small part keeps its place if it's the one that shows where
     that part sits. The part's other states belong in its component's gallery.
   - Keep the rest only when the view decides something the gallery can't show, such as which control a notice is on,
     what it says, or what else changes with it. A flow that asserts the same words covers what a notice says.
   - A menu mocked at a position written in the mock doesn't show where the app opens it. One such mock is enough.
3. **Is it another look at a state already shown?** Keep one Dense, one light and one narrow mock per screen. Keep more
   only where that version has broken before, which `git log` can say, or lays out differently.
4. **Does it look the same as another but get there differently?** A picture can't show that. Make it a test, or drop
   it if a test already covers it.
5. **Is it in the right place?** Its file and subject are those of the view it shows. When every state is inside one
   part of the window, such as the palette or a panel, draw that part alone. Its sample data is in
   `model::fixtures` when several mocks or tests use it, and doesn't repeat what's there.
6. **Does its set-up earn its keep?** Look for a mock-only method that nothing calls, or that a handler the app already
   has could replace.

A mock also checks that its state renders without a panic. Before you drop one, name the mock or flow that still draws
the same code, and read the flow to see that it reaches the state.

## Then look for what's missing

Compare each component's props, and each view's states and the notices it can show, with what the mocks show. Add only a
state that passes question 1.

## Report

Show one table: the mock, then keep, drop, move, test or add, and one line of reasoning that names the mock or test that
covers it. Mocks that go for the same reason share a row. Put the mocks to keep on one line under the table instead,
unless the reason isn't obvious. If a picture shows a bug, report it under the table. Don't fix it as part of the audit.
Wait for sign-off, then apply the verdicts.

## Applying the verdicts

Add or move the replacement first, so no state goes unshown in between. When you drop a mock, remove what only it
needed: mock-only methods, visibility widened for them, helpers and fixtures. Search for its id in tests, docs and
skills, which open some mocks by name. Then run `cargo mocks` against a baseline saved before the change. Only the mocks
in the table may be added, changed or missing.
