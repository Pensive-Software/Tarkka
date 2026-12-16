# Sandboxes

Tarkka runs every language server, and every plugin host, in a sandbox: it can read only the folders it's given, change only folders of its own, and reach no network. The `sandbox` crate makes one.

A server starts only in a trusted repository, but trust is for a repository, not for each pull request in it. rust-analyzer runs a repository's build scripts and proc macros, and Cargo runs what its `rust-toolchain.toml` and `.cargo/config.toml` name. Opening a pull request for review runs whatever it changed them to. The sandbox is what keeps that code from reading the user's keys and tokens, changing their other files, or sending anything anywhere.

## What each one may reach

| Sandbox | Reads | Changes |
|---|---|---|
| rust-analyzer | The worktree, its own install, the Rust toolchains in `RUSTUP_HOME`, and `bin`, `registry` and `git` in `CARGO_HOME` | Its own Cargo home, target folder and temporary folder |
| tsgo | The worktree and its own install | Its own temporary folder |
| A plugin host | Tarkka's executable, the plugin's folder and module, and the worktree | The plugin's `/data` folder and its compiled modules |

Each server's folders of its own are in `language-servers/sandbox/<server>` in the cache folder.

rust-analyzer can read the crates Cargo has downloaded but not change them, so a pull request can't plant code in a crate the user's own builds compile. For the same reason it builds into a target folder of its own for each worktree, never the worktree's `target`, and runs no `RUSTC_WRAPPER`, such as a compiler cache. Its Cargo home is a folder of its own that links to `bin`, `registry` and `git` in the user's, so it reads none of their Cargo settings or credentials. Its `Cargo.lock` is a copy in its target folder, taken from the worktree each time it starts, which Cargo uses through `CARGO_RESOLVER_LOCKFILE_PATH`, so a workspace without one, as a library often is, still resolves. That takes Rust 1.97 or later.

With no network, Cargo works offline. A repository's crates must be downloaded already, by a build of the user's own or `cargo fetch`, before rust-analyzer can analyze code that uses them.

When the system can't make a sandbox, the server doesn't start, and its notice says why. Nothing runs outside one.

## Windows

A sandbox is an AppContainer. A process in one can open only what grants its container, a capability it holds, or every app package, as Program Files does. It holds no network capability, so it can't reach the network or the machine's own ports.

Tarkka grants each folder a sandbox needs to a capability named from that folder's path, so the sandboxes given one folder share the grant. Windows writes the grant onto every file under the folder, about a tenth of a millisecond for each file, the first time a sandbox needs it. A small repository takes moments, a toolchain about 7 seconds, and a repository of 270,000 files about 35. Later starts see the grant is there and skip it, and files made later inherit it. `language-servers/sandbox/grants` lists the grants that finished, so one cut short, as when Tarkka closed while it ran, is done again.

The grants stay after Tarkka stops using a folder. They let only a Tarkka sandbox read it.

A job holds each sandboxed process and everything it starts. Stopping a server ends the job, and so does Tarkka going away. The job also keeps its processes off the clipboard, the desktop and other programs' windows.

In a sandbox, rustc can't ask Windows where Visual Studio is, so Tarkka finds Visual Studio's linker and libraries as it starts rust-analyzer, and passes them in.

Compared to a server outside one, a process starts as fast, and reads files about 10 to 25% slower.

## Linux

Landlock keeps the process to its folders and the system's own, such as `/usr` and `/etc`. A seccomp filter refuses it any socket, so it reaches neither the network nor another program's Unix socket, such as the session bus. Landlock is in Linux 5.13 and later. Without it, servers don't start.

## macOS

`sandbox-exec` runs the process with a Seatbelt profile that denies everything, the network included, then lets it read the system's own folders and change only its own.

## Not done yet

- Tarkka doesn't show that it's granting a large folder. The server is slow to start, the first time, with no word why.
- The target folders aren't cleaned up when a worktree goes away.
- A server outside Tarkka's sandbox could analyze a repository the user hasn't trusted, which isn't allowed yet.
