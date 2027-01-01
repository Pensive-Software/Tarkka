# Contributing to Tarkka

## Setting up your machine

You need Rust, a few system libraries and Git 2.37 or newer. On Debian or Ubuntu, `script/bootstrap` does steps 1 and 2 for you.

### 1. Install Rust

Follow the instructions at [rustup.rs](https://rustup.rs). You don't need to pick a version: the first time you build Tarkka, rustup reads `rust-toolchain.toml` and downloads the one it names.

### 2. Install system libraries

Tarkka draws its interface with [GPUI](https://www.gpui.rs), which uses your operating system's windowing, font and graphics libraries.

**Debian / Ubuntu**

```sh
sudo apt install build-essential libfontconfig-dev libxkbcommon-x11-dev mesa-vulkan-drivers
```

| Package | Why |
|---|---|
| `build-essential` | C compiler and linker, which Rust uses for the final program and a few dependencies |
| `libfontconfig-dev` | Finds the fonts on your system |
| `libxkbcommon-x11-dev` | Keyboard layouts. It also installs `libxcb1-dev`, which GPUI links against |
| `mesa-vulkan-drivers` | Vulkan drivers, including a software one, so mocks render on machines without a GPU |

Tarkka also loads the Wayland or X11 and Vulkan libraries when it starts. Any desktop Linux install already has them.

**macOS**

Run `xcode-select --install` for Apple's Command Line Tools, which include Git. Only a release build needs full Xcode, to compile the Metal shaders ahead of time.

### 3. Build and run

```sh
git clone https://github.com/Pensive-Software/Tarkka
cd Tarkka
cargo run
```

The first build takes a few minutes. Later ones only recompile what changed. There's nothing else to install: Tarkka downloads the language servers it uses.

| Command | What it does |
|---|---|
| `cargo run <path>...` | Opens the repositories at those paths. Without one, it opens the worktree you last had open. |
| `cargo demo` | Opens sample projects, so you can click around without touching your repositories or settings. Ctrl Shift M, or Cmd Shift M on macOS, lists every mock and opens any of them. |
| `cargo demo -- --mock project/unsaved --size 1280x800` | Starts the demo on one mock, at that window size. |
| `cargo mocks [filter]` | Renders mocks to PNGs in `target/mocks`, without opening a window. |
| `cargo mocks --save-baseline` | Renders mocks and keeps a copy, so later runs list the ones that changed. |
| `cargo mocks --matrix <filter>...` | Renders the matching window mocks across window sizes, zooms and densities. |

### Running in a browser

Tarkka also runs in a browser tab with WebGPU or WebGL 2, on the sample projects. Install [Trunk](https://trunkrs.dev) once with `cargo install trunk --locked`, then run `trunk serve --config crates/tarkka/Trunk.toml` and open http://127.0.0.1:8765. Add `?mock=project/unsaved` to the address to start on that mock. The page reloads when you save.

### The window icon on Linux

On Wayland, a plain `cargo run` shows a generic icon, because the icon comes from an installed desktop entry. Run `script/install-desktop-entry` once to install it.

The entry also adds Tarkka to your app launcher, which only works after `cargo install --path crates/tarkka` puts `tarkka` on your `PATH`.

## Finding your way around

- [docs/architecture.md](docs/architecture.md): the crates, and the rules between them. Read it before you change code.
- [docs/design.md](docs/design.md): the feel Tarkka aims for. Read it before you change how something looks.
- [docs/glossary.md](docs/glossary.md): words that mean something specific here.

## Inspecting variables in a debugger

A normal debug build gives you backtraces and breakpoints, but no variables, because leaving them out makes rebuilds much faster. To see them, run `cargo build --profile debug-deps` and point your debugger at `target/debug-deps/tarkka`. It builds in a folder of its own, so your normal build stays warm.

## Packing an installer

`script/package` builds a release and packs it with [Velopack](https://velopack.io) into `target/package`: a `Setup.exe` on Windows, where it runs in Git Bash, a `.dmg` on macOS, and an AppImage on Linux. It needs the [.NET SDK](https://dotnet.microsoft.com/download), version 8 or newer, and full Xcode on macOS. The version is the one in `crates/tarkka/Cargo.toml`, and what it changes comes from its section in [CHANGELOG.md](CHANGELOG.md).

On Linux it also packs a `.deb` and a `.rpm`, which Velopack doesn't update. In those, the Update button opens `https://updates.pensivecode.com/download` instead. It runs on Debian or Ubuntu, and needs `sudo apt install rpm squashfs-tools`. What it packs only runs on systems with a glibc at least as new as yours, so the workflow below uses Ubuntu 22.04.

The Installers workflow does the same on GitHub for Windows, Linux, Apple silicon and Intel Macs, and keeps the results with its run. It runs on master after a merge that changes the version or how installers are made, so release from that run. To try a change to how installers are made before merging it, run the workflow on your branch from the Actions tab.

An installed Tarkka looks for updates on `https://updates.pensivecode.com`, and only takes a release list signed with one of the YubiKeys in `crates/update/release_keys.pub`. To try an update with a server and a key of your own:

1. Make a key with `ssh-keygen -t ed25519 -f trial-key`.
2. Pack two versions with `TARKKA_UPDATE_SERVER` set to a local address, such as `http://127.0.0.1:8000`, and `TARKKA_UPDATE_KEYS` set to what's in `trial-key.pub`. Install the older one.
3. Put the channels of the newer one, from its `releases.<channel>.json`, in a file called `list`, and sign it with `ssh-keygen -Y sign -n tarkka-releases -f trial-key list`.
4. Make a `releases.json` out of `list` and `list.sig`, in the format that [`signed.rs`](crates/update/src/signed.rs) describes, and serve it from that address next to the newer one's packages.

Nothing is signed with a certificate yet, so Windows and macOS warn before they open an installer that was downloaded.

## Settings for your machine

`.cargo/local.toml` holds Cargo settings for one machine, and Git ignores it. Only use it for how fast Tarkka builds, not what it builds, so your builds match CI.

Old builds pile up in `target/`. [cargo-sweep](https://github.com/holmgr/cargo-sweep) deletes the ones you haven't used for a while, such as `cargo sweep --time 7`.

## Before opening a pull request

Run `script/check`, which runs the checks CI runs, except the one for security advisories in dependencies. CI rejects any warning, and a test module or mock-only code written inline in a source file instead of in a `tests.rs` or `mocks.rs` of its own.

CI checks dependencies for security advisories on pull requests that change them, and on master every day. The daily runs are on the [Advisories workflow page](https://github.com/Pensive-Software/Tarkka/actions/workflows/advisories.yml?query=event%3Aschedule). `deny.toml` is where to ignore an advisory, with the reason.

`script/check` only covers the platform you run it on. CI builds every pull request on Linux, and all three platforms after each merge to master. To build another platform before merging, add its label to the pull request:

| Label | Add it when the pull request changes |
|---|---|
| `ci:macos` | Keyboard shortcuts, or code behind `cfg(target_os = "macos")` |
| `ci:windows` | File paths and file names, how Tarkka runs `git`, the config folder, or code behind `cfg(windows)` |
| `ci:all` | The window frame or title bar, code behind `cfg(unix)` or `cfg(target_os = "linux")`, dependencies in `Cargo.lock`, the CI workflow, or anything you're unsure about |

Adding or removing a label reruns CI with the new set of platforms.

Windows runs only the unit tests. Its CI runner can't render mocks yet (PEN-24), and the flows are skipped with them, so try a change to what the app does on a Windows machine if you can.

### Pictures

A pull request that changes the UI shows it in its description. Keep to the few pictures that explain the change, cropped to what changed, with a before and an after side by side in a table. One that changes nothing on screen says so in its first lines, so nobody takes its pictures for forgotten, and in a stack it says which pull request has them.

The repository is public, so only use sample data, such as what `cargo mocks` renders, never a real project or your screen.

Pictures live on the `pr-assets/shared` branch, which is never merged, in a folder per pull request. Adding them takes write access. This leaves your working tree and branch alone:

```bash
pr=342 images=(before.png after.png)
export GIT_INDEX_FILE=$(mktemp -u)
git fetch -q origin pr-assets/shared && base=$(git rev-parse FETCH_HEAD)
git read-tree "$base"
for image in "${images[@]}"; do
  git update-index --add --cacheinfo "100644,$(git hash-object -w "$image"),$pr/$(basename "$image")"
done
commit=$(git commit-tree "$(git write-tree)" -p "$base" -m "Images for #$pr")
unset GIT_INDEX_FILE
git push origin "${commit}:refs/heads/pr-assets/shared"
echo "$commit"
```

If the push is rejected, someone else pushed first, so run it all again. Never force it, which would drop their pictures.

Link by commit, so that a later picture doesn't change what a description shows:

```markdown
![Before: the first click deletes](https://raw.githubusercontent.com/Pensive-Software/Tarkka/<commit>/342/before.png)
```
