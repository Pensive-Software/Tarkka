# Plugins

A plugin adds to Tarkka without being built into it. For now a plugin can add language servers.

A plugin is a folder in the `plugins` folder of Tarkka's config folder:

- `~/.config/tarkka/plugins/` on Linux and macOS
- `%APPDATA%\Tarkka\plugins\` on Windows

Its `plugin.toml` says what it adds, and its WebAssembly component does the work. Tarkka reads the plugins when it starts. A plugin it can't use shows as a notice saying why, and the other plugins still load.

## The API

The component is built against the `plugin` world in [`crates/plugin/wit/plugin.wit`](../crates/plugin/wit/plugin.wit), a [WIT](https://component-model.bytecodealliance.org/design/wit.html) package. That file is the API: what Tarkka calls, and what a plugin can call back.

- `host` is what any plugin can ask of Tarkka, such as writing to its log.
- `language-server` is what a plugin exports to analyze files: a `server` resource for each worktree, and a `document` resource for each file open in it, with hover, definition, inlay hints and semantic tokens. A server's `start` can refuse, as for options it can't use, and the notice shows its reason. Its `files-changed` says files in the worktree may have changed on disk. Tarkka has no watcher yet, so it only says so, without paths, when its window comes back to the front.
- `language-events` is what a server tells Tarkka between calls: diagnostics, and that its analysis changed.

Offsets are UTF-8 bytes in the text Tarkka last gave the server, so neither side converts positions, and every answer is checked against that text before Tarkka uses it. A server is called from one thread, one call at a time. Between calls Tarkka calls its `work` while it says more is waiting, so it can index or check in steps rather than all at once.

A feature that isn't about languages becomes an interface of its own in the same world. A plugin exports every interface in the world, and Tarkka only calls the ones its manifest declares.

## A language server plugin

```toml
id = "soopy-java"          # lowercase letters, digits and dashes, unique among plugins
name = "Soopy Java"
version = "0.1.0"
description = "Java analysis from Soopy Code's engine"

[[language_server]]
id = "soopy-java"           # its provider ID, unique among every server Tarkka knows
name = "Soopy Java"
module = "soopy-java.wasm"  # relative to the plugin's folder
languages = ["java"]        # the language registry's IDs
group = { id = "java", name = "Java" }  # the Languages settings page it's listed on

[[language_server.option]]  # shown on that page, and given to the server's `start`
key = "inspections"
name = "Inspections"
description = "Which problems to report"
choices = [{ value = "all", label = "All" }, { value = "errors", label = "Errors only" }]
```

A server whose group already has servers, such as `rust`, is offered as an alternative to them. A server named like one Tarkka already knows, such as `tsgo`, is left out.

In Rust, a plugin is a `cdylib` crate built for `wasm32-wasip2`. The plugin SDK in the `tarkka-plugins` repository wraps the API in plain traits, with helpers for offsets, files, options and background work, so start there. A plugin in another language generates its side of the API from the WIT with a bindings generator such as [`wit-bindgen`](https://crates.io/crates/wit-bindgen), as [`crates/plugin/fixtures/test-plugin`](../crates/plugin/fixtures/test-plugin), the one the tests install, does in Rust. `plugin::WIT` is the WIT a build of Tarkka has, so a plugin's tests can check they agree with it.

## The sandbox

A plugin runs in [Wasmtime](https://wasmtime.dev). It has WASI 0.2's filesystem, clocks and random numbers, so `std` works, but it can't run programs, open sockets or read the environment, and what it prints goes to Tarkka's standard error. A language server sees three folders and nothing else:

| Path | What it is | Access |
|---|---|---|
| `/workspace` | The worktree it analyzes | Read |
| `/plugin` | The plugin's own folder, for data it ships with | Read |
| `/data` | `language-servers/plugin-data/<plugin id>` in the cache folder, for indexes it keeps between runs. Every worktree's server shares it. | Read and write |

A server starts like any other: the first time a file in its language opens in a trusted repository. It runs on a thread of its own. Its component is compiled the first time it starts after Tarkka launches. Closing it interrupts a call in progress. A call that traps stops the server, and the notice says why.

## How it's built

- `plugin` finds plugins, checks their manifests, and instantiates their components in a sandbox. Its `PluginServers` turns each language server into a `ServerProvider`, and a running one into a `LanguageSession`.
- `lsp` offers the plugins' servers next to its own, and starts one through `PluginServers`.
- `tarkka` loads the plugins in the config folder as it starts.

## Not done yet

- **Folders a plugin asks for.** A Java server needs the JDK's class library and the build's dependency jars, which aren't in the worktree. A manifest could ask for folders, such as `JAVA_HOME` or `~/.m2/repository`, that the user lends it read-only.
- **A compile cache.** A large component, such as a whole Java engine, takes seconds to compile, and that happens every time Tarkka launches. Wasmtime can keep compiled code in the cache folder.
- **Edits.** A change sends the whole text. Sending the edits instead would save copying a large file on each keystroke.
- **More of the editor.** Completion, references, rename, code lenses and the rest of what Soopy Code's engine does need interfaces, and Tarkka needs the features they'd fill.
- **Watching the worktree.** `files-changed` never names the files yet. A watcher would let it, so a server could skip checking the rest.
- **Progress.** Tarkka shows no progress for any language server yet. When it does, a `language-events` call for it would show a long first index.
- **Limits.** Nothing caps a plugin's memory yet, past WebAssembly's 4 GiB.
- **Untrusted repositories.** A plugin's server only reads the worktree, so it could analyze a repository the user hasn't trusted, which a server run as a process can't.
- **Settings.** A page listing the plugins installed, and which loaded.

## Converting Soopy Code's Java engine

Soopy Code's engine (`ide-java`, `ide-java-ide`, `ide-java-inspections`, `ide-java-lombok`) already builds for `wasm32`, for its web build, and type-checks for wasm32-wasip2 as it is. Its `cfg(target_arch = "wasm32")` gates also apply to wasm32-wasip2, so it builds without threads, sqlite, `notify` or Gradle and Maven imports. What a plugin needs:

1. **A plugin crate.** A `cdylib` built for wasm32-wasip2 with the plugin SDK implements a server and its documents by calling `JavaQueries` and `JavaPlugin` directly, without `Workbench`. The engine counts offsets in characters, and `TextSnapshot` converts them to and from the API's bytes.
2. **Files.** `LocalFs` is gated off on wasm32 because of `notify`. A `FileSystem` over `std::fs` rooted at `/workspace` works under WASI.
3. **The project model and class library.** On wasm32 the host gives the engine a `ProjectModel` and each archive's bytes through `add_archive`. The plugin can guess source roots from the usual layouts. The JDK's `java.base.jmod` or `ct.sym`, and dependency jars, need the folders a plugin asks for, above.
4. **Background work.** On wasm32 the engine's indexing is a queue that `advance()` drains a step at a time, which is what `work` is for. Its `files_changed` takes what `files-changed` says.
5. **Stack.** Inferring nested generics recurses deeply, and native builds give it a 16 MiB thread. Tarkka allows 32 MiB of WebAssembly stack, and the plugin should link with a large shadow stack too, such as `-C link-arg=-zstack-size=16777216`.

The engine reports parameter-name hints but not inferred types. Its highlighting comes from `analyze`, not a query, and the plugin turns it into tokens.
