# Agent guide

Tarkka is a review-first Git client written in Rust with GPUI.

## What to read

Read a doc when the task needs it, not before every task.

| When you're | Read |
|---|---|
| Changing code in `crates/` | [docs/architecture.md](docs/architecture.md) |
| Changing how something looks or feels | [docs/design.md](docs/design.md) |
| Changing how conflicts are settled | [docs/conflicts.md](docs/conflicts.md) |
| Opening a pull request | "Before opening a pull request" in [CONTRIBUTING.md](CONTRIBUTING.md), for the labels that build other platforms |
| Catching a branch up with another, or cleaning up after a merge | "Merging a pull request" in [CONTRIBUTING.md](CONTRIBUTING.md) |
| Unsure what a word means here | [docs/glossary.md](docs/glossary.md) |

A mock here is a view or component drawn in one state, not a test double. Those are called fakes.

## What to write down

Put what you know in the first of these places that fits:

1. **A check.** If clippy or a script can enforce it, the message it prints is the documentation.
2. **A comment or module header**, if one module owns it.
3. **A doc**, if it spans modules and is a reason, a rule or an option we turned down.
4. **The pull request**, if it says what a change does.

If it fits none of them, leave it out. A new feature is no reason to edit a doc, and a Markdown file is never the spec for how Tarkka behaves. Flows and mocks show that.

## Checking your work

- While you work, run only the tests and mocks for what you're changing.
- Run `script/check` once the work is finished, and again only if something changes after it. It runs the checks CI runs and prints one line for each, then the output of any that failed. CI rejects any warning. The tests are the slow part, so it skips them until the rest passes.
- To run some of the tests, filter them by name with `cargo test <name>`, not by crate. `cargo test -p <crate>` picks dependency features for that crate alone, so it recompiles dependencies the workspace build already has.
- To check UI, run `cargo mocks <filter>` and open the PNGs it prints. It renders without a window or display, so use it instead of launching the app.
- Before changing UI, run `cargo mocks --save-baseline`. Each `cargo mocks` after that lists the mocks whose pixels changed, with a picture of each change in `target/mocks-diff`. Check that only the mocks you meant to change are listed.
- To check how a window's layout holds up at other window sizes and zooms, use the `responsiveness` skill, or run `cargo mocks --matrix <filter>` and look at the images, the 200% ones first. Do this in the change that adds a screen, for each of its states that can be acted on.
- To click through the app, open it in the T3 preview with the `web-preview` skill. `cargo mocks` is still how to check what a view looks like.

## Before building a tool

If a task asks for a new script or tool, first say what could already do the job, such as a mock or `FakeGit`, and why it isn't enough.

## Worktrees

- To start a new thread for a task in its own worktree, use the `pooled-thread` skill. It reuses a worktree with a warm build.
- If your checkout is a slot in that pool (`script/worktree list` shows it), run `script/worktree release` when the user says the work is done. It keeps the branch, so delete the branch after releasing if its pull request has merged. Then start any queued tasks with the `pooled-thread` skill.

## Skills

Repo skills live in `.agents/skills/`, and each one is linked from `.claude/skills/`. When adding a skill, turn off automatic invocation for both harnesses unless asked for one that runs on its own: `disable-model-invocation: true` in the frontmatter, and `policy.allow_implicit_invocation: false` in `agents/openai.yaml`.
