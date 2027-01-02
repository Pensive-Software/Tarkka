# Plugins

A plugin adds to Tarkka without being built into it. For now a plugin can add language servers.

A plugin is a zip in the `plugins` folder of Tarkka's config folder:

- `~/.config/tarkka/plugins/` on Linux and macOS
- `%APPDATA%\Tarkka\plugins\` on Windows

The `plugin.toml` at the zip's root says what it adds, its WebAssembly module does the work, and it can hold any other files the plugin reads. A folder there works too, for a plugin being written. Tarkka watches the folder, so a plugin starts, is replaced or stops as it's put there or taken away, without a restart. Files and folders whose names start with `.` are skipped, so an installer can prepare one there and rename it. A plugin Tarkka can't use shows as a notice saying why, and the other plugins still load.

Tarkka unpacks each zip in its cache folder, and refuses one with links, paths that leave it, names another system would read differently, or more than it allows of files and bytes.

## Plugins that come with Tarkka

Tarkka downloads these from its update server rather than having them in the installer. [`bundled.json`](../crates/plugin/src/bundled.json) pins the version each Tarkka runs by its zip's hash, so an update to Tarkka updates them too, and the server needn't be trusted. They're unpacked in `bundledplugins/<plugin id>` in the cache folder. Uploading the zip comes before releasing the Tarkka that pins it. A download that fails is tried again, after longer each time, and one that lost files is downloaded again.

What one of these asks for is accepted without asking the user, so only a plugin that matches its pin counts as one. A plugin in the `plugins` folder with the same ID is ignored, or anything put there could pass for Tarkka's. For the same reason its servers are called what the plugin is, such as `soopy-java`, or that and a dash and more, such as `soopy-java-lint`, and no other plugin can have a server called that. To work on one, turn on "Use my own copy" on its page in Settings, which shows while there's a copy. That's a setting for the machine, which a project's settings file can't change, and the copy is treated like any other plugin, with a `/data` of its own.

## The API

The API is the [`plugin-protocol`](../crates/plugin-protocol/src/lib.rs) crate: plain Rust types for every call, which cross as [postcard](https://docs.rs/postcard) through a small calling convention the crate's docs describe. A plugin exports `tarkka_call`, which answers what Tarkka asks, and imports `tarkka.call`, to ask Tarkka for something. A request or reply is bytes in the plugin's memory, and Tarkka copies them out before it reads them.

- `calls` is what Tarkka asks of a plugin. For language servers that's starting a server for a worktree, opening each file in it, and hover, definition, inlay hints and semantic tokens on an open file. `Start` can refuse, as for options it can't use, and the notice shows the reason. `Change` sends what changed in an open file as edits, rather than its whole text, so a keystroke in a large file sends a character. Every list of edits, in a change, a rename or a completion, has its spans in the text as it was before any of them, in order and not overlapping, and `Edit::apply_all` applies one. A server whose copy a change doesn't fit says so, and Tarkka closes the file and opens it again with its whole text, at the change's revision. Work a plugin reports through `Progress` is kept apart from Tarkka's own, so its IDs can be anything. `FilesChanged` says which files in the worktree changed on disk. Tarkka watches each plugin server's worktree, and sends the paths a moment after they stop changing, or every two seconds while something keeps writing there. When it can't tell which changed, it says any may have, and then the server checks cheaply.
- `host` is what a plugin asks of Tarkka, from any of its threads: writing to its log, a file's diagnostics, items in the title bar, and that its analysis changed.

Servers and files are numbers the plugin hands out. Each text of a file has a revision, which diagnostics name: 0 when a server first opens the file, one more at each change, and on from where it was when it's opened again, so diagnostics a thread was still working out for the text it had before aren't taken for its text now. Offsets are UTF-8 bytes in the text Tarkka last gave the server, so neither side converts positions, and every answer is checked against that text before Tarkka uses it. Tarkka makes its calls from one thread, one at a time. Between calls it calls `Work` while the server says more is waiting, so it can check in steps, or wait on its own threads.

A plugin is built with the protocol's `VERSION`, which it exports, and Tarkka runs only a plugin built with its own. A feature that isn't about languages adds calls of its own, and Tarkka only makes the calls a plugin's manifest says it has.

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
group = { id = "java", name = "Java" }  # one server at a time analyzes a group

[[language_server.option]]  # shown on the plugin's page in Settings, and given to the server's `start`
key = "inspections"
name = "Inspections"
description = "Which problems to report"
choices = [{ value = "all", label = "All" }, { value = "errors", label = "Errors only" }]

[[language_server.option]]
key = "classpath"
name = "More of the classpath"
description = "Jars and class folders to compile against, beside those the build names"
kind = "paths"              # rather than a choice, as below

[[folder]]                  # a folder outside the worktree its servers read, as below
kind = "jdks"
guest = "/jdks"
why = "To compile against the JDK a project names"

[[permission]]              # something more it asks to do, which only a trusted plugin may
kind = "network"
why = "To download the libraries a build file names that aren't on this machine yet"

[[permission]]
kind = "build-tools"
why = "To ask a Gradle project's own build which libraries it uses"
```

A server whose group already has servers, such as `rust`, is offered as an alternative to them, under Languages in the Plugins settings. A server named like one Tarkka already knows, such as `tsgo`, is left out.

### Options

An option's `kind` says what the user gives for it, and `Start`'s `options` has a value of that kind for each:

| `kind` | What the user gives | What the server gets |
|---|---|---|
| `choice`, or none | One of `choices`, the first until they choose | `Choice`, with its value |
| `jdk` | One of the JDKs on this machine, or Automatic, for the plugin to choose, until they do | `Jdk`: `Any`, `Named` with the name it's lent under, such as `jdk-21.0.2`, or `Missing` with its path when it isn't lent. The manifest has to ask for the `jdks` folders. |
| `strings` | Any number of strings, such as folders to leave out or arguments for a build | `Strings`, in their order |
| `paths` | Any number of files and folders, in the project or anywhere on this machine | `Paths`, each with where the server sees it, or a sentence saying why it isn't lent |

A server starts again when its options change. They can be set everywhere or for one project. Both are the user's own settings, in Tarkka's config folder, and nothing in a repository can change either, so an option may lend a file or change how a build runs.

A path in the project is relative to the worktree, so it's the same one in each worktree, and the server sees it in `/workspace`. Tarkka doesn't check that it's there. It lends any other read-only, in `/lent`, under its own name. A folder is lent as it is. A file is a copy made as the server starts, in `plugins/lent` in the cache folder, as WASI lends only folders and lending the one it's in would show what's beside it. So a server sees a newer jar only once it starts again. These aren't lent, whoever chose them: the home folder or one that holds it, a whole drive, a folder where credentials are kept, and one reached through a link in a repository, as a pull request could change where that leads.

In Rust, a plugin is a `cdylib` crate built for `wasm32-wasip1-threads`, or `wasm32-wasip1` if it starts no threads. The plugin SDK in the `tarkka-plugins` repository wraps the protocol in plain traits, with helpers for offsets, files, options and background work, so start there. Without it, the protocol crate's `guest` feature has the calling convention, as [`crates/plugin/fixtures/test-plugin`](../crates/plugin/fixtures/test-plugin), the one the tests install, uses. A plugin in another language implements the convention and postcard itself. `plugin::PROTOCOL` is the version a build of Tarkka speaks.

## The sandbox

A plugin runs in [Wasmtime](https://wasmtime.dev). It has WASI preview 1's files, clocks and random numbers, so `std` works, but it can't run programs, open sockets or read the environment, and what it prints goes to Tarkka's standard error. A language server sees four folders, the folders its plugin asks for, and what the user chose for its [options](#options), and nothing else:

| Path | What it is | Access |
|---|---|---|
| `/workspace` | The worktree it analyzes | Read |
| `/plugin` | The plugin's own folder, for data it ships with | Read |
| `/data` | `plugins/data/<plugin id>` in the cache folder, or `plugins/data/bundled.<plugin id>` for one that comes with Tarkka, for indexes it keeps between runs. Every worktree's server shares it, and it outlives updates and removing the plugin. | Read and write |
| `/worktree-data` | A folder for the worktree in `plugins/worktree-data`, in one named as the plugin's `/data` is, for what can be made again, such as an index of the worktree. It outlives updates too, and goes once the worktree does. Two servers of one worktree may use it at once, as when two windows have it open. | Read and write |

### Folders a plugin asks for

A server sometimes needs files outside the worktree, such as the JDK's class library or the jars a build downloaded. A manifest asks for them by kind, with a `[[folder]]` for each, and Tarkka finds the folders of that kind itself and lends them read-only, so a plugin can't name any other folder:

| `kind` | What Tarkka lends |
|---|---|
| `jdks` | Every JDK installed, each at `<guest>/<name>`, such as `/jdks/jdk-21.0.2`: `JAVA_HOME`'s, the one `java` on `PATH` belongs to, and those in `~/.jdks`, SDKMAN's, `/usr/lib/jvm`, `/Library/Java/JavaVirtualMachines` and the usual vendors' folders in Program Files |
| `maven-repository` | `~/.m2/repository`, without the `settings.xml` beside it |
| `gradle-caches` | `caches/modules-2` in `GRADLE_USER_HOME`, or in `~/.gradle`, without the `gradle.properties` there |

`guest` is where the plugin sees them: a plain absolute path, apart from `/workspace`, `/plugin`, `/data`, `/worktree-data`, `/build`'s folders, `/lent` and the other folders' paths. `Start`'s `folders` lists each folder lent with its kind, so a server knows which JDKs there are without listing `guest`, and `folders_off` the kinds the user turned off, so it can say where to turn them on rather than that there are none. A folder that holds the home folder, or holds or is in one where credentials are kept, such as `~/.ssh` or `~/.aws`, is never lent, whatever an environment variable says. Nor is one the plugin's sandbox can't be let read, as on Windows a JDK only an administrator may let it read can be, and `folders` leaves it out.

They're lent without asking, since they hold code anyone can download, though none is lent until Settings has said which kinds are off, a moment after Tarkka starts. A plugin's page in Settings lists the folders of each kind found on this machine and what the plugin says it reads in them, and the user can turn a kind off. Servers that start after that can't read them.

### Trust and permissions

A plugin may ask to do more than read what it's lent, with a `[[permission]]` for each kind. Only a plugin Tarkka trusts has the permissions it asks for. A plugin that comes with Tarkka is trusted, and one the user installed is trusted once they turn on Trusted on its page under Plugins in Settings, which says what it asks to do and why. An untrusted plugin still runs, without them, and always in a sandbox. A trusted one needs none in the user's own worktrees, as Tarkka's own servers don't, and has one only on a pull request. Each kind may be asked for once:

| `kind` | What it lets a plugin do |
|---|---|
| `network` | Download files over HTTPS, with `Download`, as below |
| `build-tools` | Run the project's Gradle or Maven build, with `RunGradle` and `RunMaven`, as below |

Trust is for the build installed: the setting is `plugins.<id>.trusted.<fingerprint>`, where the fingerprint is a hash of `plugin.toml` and every other file of the plugin. An update to the plugin, or another plugin installed with its ID, isn't trusted until the user trusts it again, and a plugin under development needs trusting again after each build. Nothing is trusted until Settings has said which are, a moment after Tarkka starts, and trusting a plugin affects only servers that start after that.

`Start`'s `permissions` lists each permission the manifest asks for, with `withheld` saying why it isn't granted, if it isn't, in sentences a server can show the user as they are, such as which switch to turn on.

### Downloading files

A plugin with the `network` permission downloads files with the `Download` host call, which gives the bytes at each of the URLs it's given, in order, each or why it couldn't be downloaded. Its host reaches no network: Tarkka's own process downloads them, several at once, while the plugin's other calls go on, and gives up once the server stops. For a JVM plugin, that's how it gets the jars a build file names that aren't in the local Maven repository or Gradle's caches, keeping them in `/data`.

The URLs can come from the project, such as the repositories a build file names, which a pull request can change, so Tarkka keeps downloads plain:

- Only a plain HTTPS URL is downloaded: a host, a port if any, and a path, without a user, password, query, fragment, `.` or `..` part, or `%`, so a URL can't hide what it is. Redirects are followed, five at most, but only to HTTPS.
- Nothing is downloaded from an address on this machine or its network, such as `localhost`, `10.0.0.0/8`, a link-local address or a cloud's metadata address, which is checked on the addresses Tarkka connects to, redirects included. So a repository inside a company's network can't be downloaded from.
- No proxy is used, even one the environment names, and nothing is sent that says who the user is or what the project is: no cookies, credentials or `Referer`, and the user agent is `Tarkka`. A server that answers 401 or 403 has nothing for Tarkka, so that's `NotFound`, like 404 and 410.
- A file can be at most 128 MiB, and those in one call at most 192 MiB together, past which a file is `TooLarge`. A plugin's host downloads at most eight files at once, across all its calls.

A host whose plugin isn't granted `network` gets `NotAllowed` for every URL.

### Running the project's build

Only a project's own build tool can say all that it declares, as Gradle's files are programs, and Maven's plugins are. A plugin with the `build-tools` permission runs the worktree's Gradle wrapper with the `RunGradle` host call, or its Maven with `RunMaven`, giving it arguments and files of its own, such as an init script that writes what the build declares, or a small project of its own for Maven to resolve. The build's code is the project's, which a pull request can change, so on a pull request it runs in [a sandbox of its own](sandbox.md), never the plugin's or Tarkka's process. In the user's own worktree it runs without one, with the user's environment, and may read what the user can:

- It runs in a copy of the worktree, so it can't change the worktree. The copy has the files Git lists, not the ones it ignores, such as a `.env`, and has no `.git`. A link in the project is copied as the file it leads to, if Git lists that too, and otherwise left out. A plugin host writes the copy, sandboxed when the build is, as Tarkka's own process would follow a link an earlier build left there.
- Gradle's home is a folder of its own for each repository, with or without a sandbox, so the build reads none of the user's Gradle settings or credentials, and downloads Gradle and the libraries itself the first time. It may read `~/.m2/repository`, unless the user turned that folder off for the plugin.
- Maven's local repository is likewise a folder of its own for each repository. Maven reads the project's `.mvn`, but on a pull request neither the user's `settings.xml` nor the one beside an installed Maven, as those may hold credentials. It looks for a library in `~/.m2/repository` first, if builds may read that, and copies it from there. It downloads nothing over plain HTTP, as Maven itself hasn't since 3.8.1. A worktree's Maven build waits for one of another worktree of its repository, as Maven can't share a local repository between processes.
- It runs on the newest JDK on this machine with long-term support that runs the build tool's version, or else the newest that does. A call can name a JDK instead, as when the user chose one with a `jdk` option. When none runs the build tool, or the one named doesn't, the call answers `NoJdk`, saying which would. The build may read every JDK Tarkka finds, whether or not the user turned the plugin's `jdks` folder off, as it can't run without one. A build runs for at most 45 minutes, and stops with its server. A worktree's builds run one at a time.

A Maven build runs the version `.mvn/wrapper/maven-wrapper.properties` names: one on this machine if it's the same, or else downloaded, as [Downloading files](#downloading-files) says, whether or not the plugin has the `network` permission, and checked against the hash there if it gives one. A project that names none uses an installed Maven: `MAVEN_HOME`'s or `M2_HOME`'s, the one `mvn` on `PATH` belongs to, SDKMAN's or Scoop's, or one the user's own wrappers downloaded. Without either, `RunMaven` answers `NoMaven`. No sandboxed build of either kind runs while it could read a password beside an installed Maven, which [sandbox.md](sandbox.md#what-each-one-may-reach) explains. Tarkka starts Maven with `java` itself, as `mvnw` needs a shell, and what runs is a copy no build can change.

The plugin sees what a build made in three folders, which it can only read:

| Folder | What's in it |
|---|---|
| `/build/worktree` | The worktree's own: `project`, the copy, `files`, those the plugin gave the last build, and `out`, for what builds write for the plugin |
| `/build/gradle` | What the repository's worktrees share: `home`, which is Gradle's home, with the libraries it downloaded |
| `/build/maven` | The same for Maven: `repository`, its local repository, with every library a build resolved |

In the arguments, `{build}` stands for the path the build knows `/build/worktree` by. On this machine they're in `plugins/builds/<plugin>` in the cache folder, or `plugins/unsandboxed/builds/<plugin>` for builds without a sandbox, so nothing a pull request's build leaves behind is run without one. They go when their worktree or repository does.

On Windows, three of the JDK's methods fail in an AppContainer, for lack of access to the folders above the ones it's given. [`java-agent`](../crates/plugin/java-agent/README.md) replaces them in the JVMs a build starts.

A server starts like any other: the first time a file in its language opens in a trusted repository. Its module is compiled the first time it starts, and kept in `plugins/modules` in the cache folder, in a folder named as its `/data` is, so later launches load it instead. A plugin that runs both with a sandbox and without has both of these twice, the second in `plugins/unsandboxed`, as what a sandbox wrote isn't to be run outside one. A call that traps stops the server, and the notice says why.

### The plugin host

Each server runs in a process of its own, a plugin host, which is Tarkka's own executable started with `--plugin-host`. Tarkka sends it calls over its standard input and reads replies and the plugin's requests from its standard output, as the bytes the plugin encoded, and decodes and checks each one itself.

Tarkka stops a server by killing its host, which ends a call in progress and every thread at once. It can happen at any time, as when the plugin is replaced or turned off, and the server isn't told first, so it saves an index as it goes. That's why there's a process: Wasmtime's own way of interrupting a plugin, a check at every loop and call, made the Java engine about 1.5 times slower. The host also ends when Tarkka does, as its input closes. A plugin that crashes its host or runs out of memory takes only that process with it.

On a pull request, and always for a plugin the user hasn't trusted, the host runs in a sandbox of its own, which can read only Tarkka's executable, the plugin's folder, the worktree and the folders lent to it, change only `/data`, `/worktree-data` and the plugin's compiled modules, and reach no network. Wasmtime keeps a plugin to its folders, and the sandbox keeps the host to them too, should a plugin ever get out of Wasmtime. See [sandbox.md](sandbox.md).

Starting a host costs a process and, the first time, compiling the module. A call costs a trip through a pipe each way, which is small next to analysis.

### Threads

A plugin built for `wasm32-wasip1-threads` can start threads, through `std::thread` or a pool such as rayon's, to index or check in parallel. Each thread is another instance of the module sharing its memory, so it runs at the speed of the plugin's other code. Every thread has the same folders, but a file one thread opens can't be used from another. WASI says there's one core, so a plugin sizes its pools by the `threads` its `Start` gives, which is the machine's cores. It can start four times that many threads, at least 16 and at most 256, past which starting another fails.

When any of its threads traps, its host ends, and the server with it, with that thread's reason.

### Files outside the worktree

A definition can be in a file no worktree has, such as the source of a JDK's class. A `Location` names its file with a `FileRef`: `Worktree` has a path in the worktree, and `Supplied` a file the server supplies, by an `id`, a `name` such as `String.java`, and where it's `from`, such as `java.base, JDK 21`. Tarkka asks for the file's text with `SuppliedText` when the user goes there, and shows the reason when the server has none.

Tarkka never reads `id` as a path. It gives it back as it was, so it can be anything the server can find the text by. It should name the same text for as long as Tarkka runs, or a file that's open would differ from what the server says about it. So when the text depends on the JDK, the `id` should too. `name` picks the file's syntax and icon, and only what's after its last `/` is shown.

The file opens in a tab like any other, marked as not in the project, and only to read. The server gets `Open` with the same `FileRef`, and is asked for hover, definitions and semantic tokens in it. It isn't sent changes to it, and diagnostics can't be about it, as `PublishDiagnostics` names a path in the worktree. Only the server that supplied it is asked about it. When that server restarts, the file stays open and the new one gets `Open` for it, which it can refuse.

### Reading many files

Each file read through WASI is several calls into the host, each checked and copied, and costs about five times a native read. Listing folders costs more still. A plugin that reads a whole project, as an index does, asks for many files at once instead:

- `ListFiles` gives every file under a folder, such as `/workspace`, as paths relative to it, leaving out folders it names to skip, such as `.git` or `target`, wherever they are.
- `ReadFiles` gives the bytes of each file at the paths it's given, in order, each or why it couldn't be read.

The plugin host answers both itself, rather than Tarkka, reading natively and in parallel from the folders WASI lends the plugin. They keep to those folders as WASI does: a path can't climb out with `..`, and a link is followed only to somewhere in the same folder. Links to folders aren't listed. A reply holds every file it read, so a plugin asks for a few hundred at a time.

On the Java engine's benchmark, reading its 5,148 sources this way took its first index from 4.38 to 3.40 seconds with 16 threads, against 2.04 natively, and reading and parsing them from 2.21 to 1.28 seconds, against 0.70.

### Progress

Work that takes a while, such as a first index, shows in Tarkka's title bar while the user has the worktree open. A plugin begins or updates it with the `Progress` host call, which names the work with an ID of its own choosing, a title such as "Indexing", and, when it knows, how far along it is, from 0 to 1. `ProgressEnd` ends it. When more than one is going on, the one begun last shows. While a server starts, setting up its sandbox shows the same way, which on Windows can take a while the first time. The guest's `progress` gives a handle that ends the work when it's dropped, so a panic doesn't leave it showing.

The plugin's allocator decides how well threads scale. The default one in `wasm32-wasip1-threads`'s libc has one lock, and 16 threads allocating at once spend most of their time waiting on it. A plugin that allocates from many threads needs one that caches per thread, which the SDK sets up.

### Title bar items

A server can say something about its worktree in Tarkka's title bar that lasts longer than work does, such as that the project's build failed or that there's no JDK. `SetTitleBarItem` shows an item under an ID of the server's choosing, and the same ID again replaces it. `RemoveTitleBarItem` takes it off, and a server's items go when it stops. The guest's `show_item` gives a handle that can set the item again, and removes it when it's dropped.

An item is data, which Tarkka draws in its own style: a short label, an icon from a fixed set, a neutral, warning or error tone, a description in Markdown, and up to a few actions, such as "Retry build". The server's name goes before the label, to say whose it is. Every server's items share one place in the title bar, errors first and then warnings. They take only the room Tarkka's own controls leave: it names up to two and counts the rest, then shows only an icon, then nothing. A server that keeps changing its items has only the latest drawn, at most ten times a second. A click opens a card with all of them, their descriptions and a button for each action. [`TitleBarItem`](../crates/plugin-protocol/src/lib.rs) says how much of an item shows, and how many a server can have.

A click on an action calls `ActOnTitleBarItem` with the item's ID and the action's, after whatever the server is doing. It tells the server only that, and gives it nothing it didn't have. Another click on the same action does nothing until the server has heard of the first, and one whose item or action is gone by then is dropped.

A description can quote the project's build, which anyone may have written. Tarkka loads no image in it, and opens only web and mail addresses, on a click. A plugin puts what it quotes in a block of code with the guest's `code_block`, whose fence is longer than any in the text. Tarkka shows `�` for each character in a description that shows nothing, such as a zero-width space, rather than taking it out, which could join the backticks around it into a fence that ends the block.

## How it's built

- `plugin-protocol` is the API, which both Tarkka and plugins build against.
- `plugin` finds plugins, unpacks them, downloads those that come with Tarkka and checks their manifests. Its `process` module starts a plugin host for each server and talks to it, and its `wasm` module, in the host, runs the module and its threads in a sandbox. Its `PluginServers` turns each language server into a `ServerProvider`, and a running one into a `LanguageSession`.
- `lsp` offers the plugins' servers next to its own, and starts one through `PluginServers`.
- `plugin`'s `folders` module finds the folders of each kind a manifest can ask for.
- `plugin`'s `chosen` module turns what the user chose for a server's options into what the server is told, and lends the files and folders among it.
- `plugin`'s `download` module downloads files for plugins, in Tarkka's own process.
- `plugin`'s `build` module runs Gradle and Maven builds for plugins, and has the copies they run in made.
- `ui`'s `plugins` module makes the Plugins settings, which list rust-analyzer and tsgo as plugins too, has the backend find the plugins again when they or the settings change, and tells it which kinds of folder are off and which plugins are trusted.
- `tarkka` says where plugins are, and runs as a plugin host when started with `--plugin-host`.

## Not done yet

- **More of the editor.** The protocol has calls for completion, references, rename and code lenses, which a server answers with nothing when it can't, but Tarkka has none of those features yet, so it never makes them. Quick fixes, signature help, outlines and the rest of what Soopy Code's engine does need calls too.
- **Limits.** Nothing caps a plugin's memory yet, past WebAssembly's 4 GiB, or what it asks its linker for.
- **Untrusted repositories.** A plugin's server only reads the worktree, so it could analyze a repository the user hasn't trusted, which a server run as a process can't.
- **Running as administrator on Windows.** A sandbox Tarkka starts then isn't told which drive a path is on, which `wasmtime-wasi` asks for to list a folder or to make, rename or remove one, so a plugin can only read and write files, and Tarkka says so. `ListFiles` and `ReadFiles` still work, as Tarkka compares the paths of the volume's device instead. Patching `wasmtime-wasi` to fall back to `\\?\GLOBALROOT` paths, which do work there, or answering WASI's folder calls in Tarkka, would fix it.
- **Settings.** Why a plugin didn't load is only in a notice, not on a page of its own.
- **Downloads.** Settings doesn't say which hosts a plugin downloads from, nor does anything cap how much it downloads over time. A plugin can't download through a proxy, or from a repository inside the user's network.
- **The user's Gradle settings.** A build in the user's own worktree could use the user's Gradle home, with the credentials and libraries in it, but uses one of Tarkka's, as it does on a pull request.
- **Other build tools.** A plugin can run Gradle only through a wrapper at the top of the worktree, not an installed `gradle`. Maven isn't given a `toolchains.xml`, so a build that asks for a toolchain fails, and one kept only on a company's own server can't be downloaded. A build that needs credentials, as for a company's own repository, or what Git ignores, fails.

## Converting Soopy Code's Java engine

Soopy Code's engine (`ide-java`, `ide-java-ide`, `ide-java-inspections`, `ide-java-lombok`) already builds for `wasm32`, for its web build. Its `cfg(target_arch = "wasm32")` gates also apply to `wasm32-wasip1-threads`, so as it is it builds without threads, sqlite, `notify` or Gradle and Maven imports. What a plugin needs:

1. **A plugin crate.** A `cdylib` built for `wasm32-wasip1-threads` with the plugin SDK implements a server and its documents by calling `JavaQueries` and `JavaPlugin` directly, without `Workbench`. The engine counts offsets in characters, and `TextSnapshot` converts them to and from the API's bytes.
2. **Threads.** The engine's wasm32 gates turn off its worker threads along with what WASI can't do. Gating threads on a feature of their own, rather than on wasm32, keeps them in the plugin. With them, and an allocator that caches per thread, indexing a large project took 2.5 times as long as native, against 15 times on one thread.
3. **Files.** `LocalFs` is gated off on wasm32 because of `notify`. A `FileSystem` over `std::fs` rooted at `/workspace` works under WASI.
4. **The project model and class library.** On wasm32 the host gives the engine a `ProjectModel` and each archive's bytes through `add_archive`. The plugin can guess source roots from the usual layouts. The JDK's `java.base.jmod` or `ct.sym`, and dependency jars, are in the folders a plugin asks for: `jdks`, `maven-repository` and `gradle-caches`.
5. **Background work.** On wasm32 the engine's indexing is a queue that `advance()` drains a step at a time, which is what `Work` is for. Its `files_changed` takes what `FilesChanged` says.
6. **Stack.** Inferring nested generics recurses deeply, and native builds give it a 16 MiB thread. Tarkka allows 32 MiB of WebAssembly stack, and the plugin should link with a large shadow stack too, such as `-C link-arg=-zstack-size=16777216`, and give its own threads large ones.

The engine reports parameter-name hints but not inferred types. Its highlighting comes from `analyze`, not a query, and the plugin turns it into tokens.
