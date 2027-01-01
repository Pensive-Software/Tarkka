# Tarkka

A review-first Git client, for people who spend their day reading code. Written in Rust with [GPUI](https://www.gpui.rs), and named after the Finnish word for *precise*.

> [!NOTE]
> Tarkka is in early development. Expect some things to move.

## Getting started

1. Install [Rust](https://rustup.rs), which picks the right version by itself.
2. Build Tarkka and run it on a folder:

```sh
git clone https://github.com/tarkka-sample/tarkka
cd tarkka
cargo run --release -- ~/code/harbor
```

## Keys

| Key | What it does |
|---|---|
| `Ctrl K` | Opens the palette, where every command is |
| `Ctrl P` | Filters the files |
| `Ctrl Enter` | Commits what's staged |

## How it's put together

Each crate is a layer, and only uses the ones under it. [The architecture](docs/architecture.md) says why, and [the design](docs/design.md) says how it should feel.

- **`ui`** draws what the models hold
- **`model`** holds the state, and asks the backends for more
  - It never blocks the window
- **`git`** runs the `git` command

<details>
<summary>Building on Linux</summary>

Install `libxkbcommon-dev` and `libwayland-dev` first.

</details>

## Still to do

- [x] Review a branch
- [ ] Trace a line through its history
