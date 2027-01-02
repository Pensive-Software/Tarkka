# Tarkka

A code editor and Git client for people who spend their day reading code.

### [Try it in your browser](https://pensivesoftware.net/tarkka) · [Download](https://pensivesoftware.net/tarkka/downloads)

Tarkka is written in Rust with [GPUI](https://www.gpui.rs), which runs on the web too. So the demo is the real app on a sample project, with nothing to install.

[![A pull request in Tarkka: its description, reviews, checks and merge button, with the diff right below](assets/readme/pull-request.png)](https://pensivesoftware.net/tarkka)

| Start with what needs you | Merge a whole stack |
|---|---|
| ![Pull requests that need your review, and others that change the same files as yours](assets/readme/for-you.png) | ![Merging three stacked pull requests at once](assets/readme/merge-stack.png) |

## Why

Most of our day as engineers goes to reading and judging code. We review a branch, check what an agent changed in its worktree, or trace a function back through its history. The tools we have each get part of that right.

Working with agents means working in parallel, across several worktrees, branches and often projects. Tarkka believes that every switch between these should be instant. Opening a file, jumping to a commit, and moving to another worktree should never wait on an indexer.

## Download

[Windows, macOS and Linux](https://pensivesoftware.net/tarkka/downloads). Tarkka is in early development.

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) says how to build Tarkka, and where to read about its design and its code.

## License

[FSL-1.1-ALv2](LICENSE)
