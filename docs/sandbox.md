# Sandboxes

Tarkka runs a language server in a sandbox while it reads a pull request. A plugin's server does too, with any build it runs, and one of a plugin the user hasn't trusted is always in a sandbox. A program in a sandbox can read only the folders it's given, write only to folders of its own, and reach no network, but for rust-analyzer and a project's build, which may reach the internet. The `sandbox` crate makes one.

In the worktrees of a trusted repository, rust-analyzer, tsgo and the plugins that come with Tarkka or that the user trusts run without one, as they would from the user's editor. They read what the user's own builds do, rust-analyzer shares their Cargo home and target folder, and they start at once. For a plugin that isn't trusted the sandbox guards against the plugin itself, so nothing turns it off. A branch someone else wrote counts as the user's once it's checked out in a worktree.

Trust is for a repository, not for each pull request in it. rust-analyzer runs a repository's build scripts and proc macros, and Cargo runs what its `rust-toolchain.toml` and `.cargo/config.toml` name. Opening a pull request runs whatever it changed them to. The sandbox is what keeps that code from reading the user's keys and tokens, changing their other files, or sending anything anywhere.

Someone who trusts everyone who can open a pull request, as in a company's private repository, can turn that sandbox off for a project in Settings, under Git and then Pull requests. Only a project has the setting, and a project's settings file is in the user's config folder, so nothing in a repository can turn it off.

## A pull request's files

A server reads files from disk, and a pull request's aren't in any worktree. So Tarkka puts those of its newest commit in a folder in `language-servers/pull-requests` in the cache folder, for as long as the page shows one of them. The next pull request mostly takes the same folder and writes only the files that differ, so rust-analyzer builds only those again.

The folder has no `.git`, so a server in it never needs to read the repository, and nothing the repository configures runs as Git writes the files. Files kept with Git LFS stay pointers, and submodules stay empty. What Git ignores, such as code a build generates, isn't there either, so a server can report a problem for what's missing.

Nothing installs the project's npm packages, as installing runs code a pull request can change. But when each `package.json` asks for the packages the worktree's does, and each lockfile is the same, the ones installed in the worktree are the ones it needs. Tarkka then links them beside the pull request's files, and tsgo may read them. In a monorepo, the repository's own packages link to the pull request's versions. When a pull request changes its packages, or nothing is installed, tsgo would say that each import of one is wrong, so its problems aren't shown, and its colors and hovers still are. The same goes for a package of the repository's own that only a build gives its files.

A file beside the folder, `<folder>.links`, lists those links. Tarkka removes each before Git writes there again, as Git could otherwise write through one into the user's packages.

Cargo finds the members a workspace names with a pattern, such as `crates/*`, by looking at every folder above them, which an AppContainer can't. So on Windows Tarkka names each in the `Cargo.toml` at the top of the pull request's files.

## What each one may reach

| Sandbox | Reads | Changes | Network |
|---|---|---|---|
| rust-analyzer, on a pull request | The pull request's files, its own install, the Rust toolchains in `RUSTUP_HOME`, and rustup's commands in `CARGO_HOME/bin` | A Cargo home, a target folder and a temporary folder that go with the folder of the files | The internet |
| tsgo, on a pull request | The pull request's files, its own install, and the worktree's `node_modules` when its packages are those the pull request needs | A temporary folder that goes with the folder of the files | None |
| A plugin host, on a pull request or untrusted | Tarkka's executable, the plugin's folder and module, the worktree, the folders lent to the plugin, and the folders and copies of files the user chose for its options | The plugin's `/data` folder, its `/worktree-data` for that worktree, and its compiled modules | None |
| A build a plugin runs, on a pull request | The JDKs on this machine, `~/.m2/repository`, and Tarkka's copy of Maven | A copy of the worktree, and for each build tool, the repository's home for it and temporary folder | The internet, and its own processes on this machine. On macOS, other machines can also connect to it |

Each server's folders of its own are in `language-servers/sandbox/<server>` in the cache folder, one in `repositories` and for rust-analyzer one in `targets` for each folder of a pull request's files. A file beside each names what it's for, outside the folder so the sandbox can't change it, and once that's gone, the next server to start removes the folder. Earlier versions ran every server in a sandbox, and the folders that took for a worktree go the next time its server starts. The folders of a repository's pull requests go the same way once the repository is gone. One on a drive or share that isn't there for now, as when it's unplugged, keeps its folder on Windows. On Linux and macOS, where that can't be told from its being removed, the folder goes.

A sandboxed program keeps only the variables of Tarkka's environment that finding programs, the system's folders and the language need, such as `PATH`, `HOME` and `LANG`, and rust-analyzer the proxy and certificate variables too, and may read the certificates those name. A project's build gets none of those, as Java wouldn't use them and a proxy's can hold a password. Tokens people keep in theirs, such as `GITHUB_TOKEN`, don't reach a build script.

On a pull request, rust-analyzer's Cargo home is a folder of its own, with a registry of its own, so it reads none of the user's credentials, nor the settings in the user's Cargo home, and a pull request can't plant code in a crate the user's own builds compile, or in what runs for another repository, such as a `rustc-wrapper` in the Cargo home's `config.toml`. Only its `bin` links to the user's, for rustup's `cargo` and `rustc`. For the same reason it builds into a target folder of its own, and runs no rustc wrapper, such as a compiler cache, even one the user's Cargo settings set: `RUSTC_WRAPPER` and `RUSTC_WORKSPACE_WRAPPER` are set empty, which overrides `build.rustc-wrapper` in any `config.toml`.

Cargo also reads `.cargo/config.toml`, or the older `.cargo/config`, in every folder above the one it runs in, wherever its home is, such as the user's own `~/.cargo/config.toml`, as the cache folder is in their home folder unless they moved it, and stops at one it can see but not read. Tarkka reads each above the pull request's files, and what each includes, before rust-analyzer starts. One with nothing in it that may be a secret, a setting or environment variable named like a token, credential, password, secret or key, or a URL with a password, rust-analyzer may read, so it builds as the user's own builds do. One that may hold a secret it's kept from: on Windows it can't see it anyway, and on macOS it's hidden. On Linux, where Landlock can't hide a file, rust-analyzer doesn't start while there's one, and says which and why, as moving the secret to Cargo's `credentials.toml`, or an environment variable, lets it.

Its `Cargo.lock` is a copy in its target folder, which Cargo uses through `CARGO_RESOLVER_LOCKFILE_PATH`, so a workspace without one, as a library often is, still resolves. That takes Rust 1.97 or later. The copy is taken from the pull request's files as it starts, and again whenever theirs changes, after which rust-analyzer loads the workspace again. A lockfile that's a link isn't copied, as a pull request could make it one to a key of the user's. The copy is written beside the target folder, where the sandbox can't reach, and moved into place, so Tarkka never writes through a link the sandbox put there. On Windows, a moved file keeps the permissions of the folder it was written in, so the copy then takes those of the target folder, through a handle opened before the move.

It may reach the internet, to download the crates a workspace needs into its registry, the first time and whenever a pull request adds one. So a pull request's code could send what's in its own files somewhere, which whoever opened it already has. It can't read anything else of the user's, such as the worktree's `.env`.

A plugin host in a sandbox never reaches the network. A trusted plugin with the `network` permission downloads files through Tarkka's own process instead, which downloads only plain HTTPS URLs, never from an address on this machine or its network, and without a proxy. See [plugins.md](plugins.md#downloading-files).

A trusted plugin with the `build-tools` permission has Tarkka run the project's Gradle or Maven build, which is the project's own code, on a pull request in a sandbox that isn't the plugin's. That build has no access to the worktree, only to a copy without the files Git ignores, and none to the user's Gradle home or Maven settings. It may read `~/.m2/repository`, which can hold a company's own libraries, unless the user turned that folder off for the plugin. As it reaches the internet, it could send any of what it reads somewhere. Gradle's processes talk to each other over the loopback interface, so this sandbox alone may listen. On macOS, other machines can connect to what listens too, as Seatbelt checks only that a program listens, not who connects. That gives a build little, as it reaches the internet and could connect to them itself. See [plugins.md](plugins.md#running-the-projects-build).

An installed Maven can have a `settings.xml` or `toolchains.xml` in its `conf` folder that holds a company's password. On macOS both are hidden from builds. Elsewhere a sandbox can read the system's own folders, such as `/usr` and Program Files, where Maven often is, and nothing can hide a file there. So while one of them has a password, passphrase, private key or HTTP header in it, outside its comments, no sandboxed build of either kind runs, and the reason says to move it to `~/.m2/settings.xml`. Tarkka knows only of the Mavens it finds, as [plugins.md](plugins.md#running-the-projects-build) lists.

When the system can't make a sandbox, what would run in it doesn't start, and its notice says why. It never runs without one instead.

## Windows

A sandbox is an AppContainer. A process in one can open only what grants its container, a capability it holds, or every app package, as Program Files does. rust-analyzer's holds the capability to reach the internet, and a build's does too, and the others hold none. Processes in containers of one name can open each other, so rust-analyzer has a container of its own for each folder of a pull request's files, and a project's builds one for each repository, and the copy a build runs in is made in another. None can reach the machine's own ports or the local network.

Tarkka grants each folder a sandbox needs to a capability named from that folder's path, so the sandboxes given one folder share the grant. Windows writes the grant onto every file under the folder, about a tenth of a millisecond for each file, the first time a sandbox needs it. A small repository takes moments, a toolchain about 7 seconds, and a repository of 270,000 files about 35. Meanwhile the title bar shows the server setting up its sandbox, with how far it's got. Windows doesn't say how far a grant has got, so Tarkka counts the folder's files first, keeping a random 256 of them, and checks how many of those have the grant every quarter of a second. Later starts see the grant is there and skip it, and files made later inherit it. A folder every app package may read already, such as a JDK in Program Files, where only an administrator could write a grant, isn't granted at all. `language-servers/sandbox/grants` lists the grants that finished, so one cut short, as when Tarkka closed while it ran, is done again. A folder only an administrator could grant that app packages can't read, as a JDK an installer unpacked elsewhere can be, isn't granted either, which Tarkka checks at each start before counting anything, and a plugin asking for it isn't lent it. Nor is a folder with no list of who may open it, a null DACL: anyone may open it but a sandbox, and giving it a list would shut everyone else out. A sandbox that needs to write to one doesn't start, and says how to give it a list.

The grants stay after Tarkka stops using a folder. They let only a Tarkka sandbox read it.

A job holds each sandboxed process and everything it starts. Stopping a server ends the job, and so does Tarkka going away. The job also keeps its processes off the clipboard, the desktop and other programs' windows.

A program Tarkka starts at the same moment, such as `git`, may inherit the ends of a server's pipes, which Windows lets any program started then inherit, and hold them open after the server ends. Tarkka lets them be inherited only while it starts the server, and also watches the server's process, so it notices the server ended even when its output hasn't.

In a sandbox, rustc can't ask Windows where Visual Studio is, so Tarkka finds Visual Studio's linker and libraries as it starts rust-analyzer, and passes them in.

Compared to a server outside one, a process starts as fast, and reads files about 10 to 25% slower.

## Linux

Before each start, and before Tarkka writes in one, it checks that each folder a sandbox may change is still a folder rather than a link the sandbox put in its place, which on macOS it can, and would lead the grant, or Tarkka's own writes, to wherever the link leads.

Each process starts in a process group of its own. Stopping a server ends everything in its group, and so does the server ending itself, once Tarkka notices, so a build script it started doesn't go on running. Tarkka kills what's left in the group after the server has ended but before it collects it, so the group's number can't yet be another's.

Landlock keeps the process to its folders and the system's own, such as `/usr` and `/etc`. A seccomp filter refuses it any socket, so it reaches neither the network nor another program's Unix socket, such as the session bus. rust-analyzer's filter allows only internet sockets, and netlink, which looking up names uses, so it can reach the network, the machine's own ports included. A project's build has the same filter, which also keeps its processes from leaving their process group. It may also read what `/etc/resolv.conf` leads to, often systemd-resolved's settings in `/run`. Both refuse socket pairs other than stream and seqpacket ones, as one end of a datagram pair can be connected to another program's datagram socket, such as journald's. Both refuse the kernel's keyrings, which can hold the user's secrets, such as Kerberos tickets, and System V's shared memory, queues and semaphores, which another program's can be reached through by number. Landlock is in Linux 5.13 and later. Without it, servers don't start.

## macOS

`sandbox-exec` runs the process with a Seatbelt profile that denies everything, the network included, then lets it read the system's own folders and change only its own. rust-analyzer's profile also lets it connect out, the machine's own ports included, and look up names, through mDNSResponder.

## Not done yet

- A pull request's build can change its repository's Gradle home and local Maven repository, as it can the Cargo home below.
- A pull request's build script can change the Cargo home that goes with its files, such as by adding a `rustc-wrapper` to its `config.toml`, and the repository's next pull request, whose files take the same folder, has that too. It's in the sandbox as well, so it reaches no more than the pull request's own code could. A Cargo home for each pull request would end that, at the cost of downloading every crate again for each.
- On Linux and macOS, a process that leaves its process group, as `setsid` does, isn't stopped with its server. It stays in the sandbox. Refusing `setsid` would also refuse rust-analyzer, which starts `cargo check` in a group of its own. A project's build is refused it on Linux. On macOS, Gradle is told not to use the native code that would have its own process leave, but a plugin or script of the project's still can.
- On Linux and macOS, rust-analyzer and a project's build can reach the machine's own ports and the local network, which on Windows it can't. Landlock can keep it to ports such as 443 from Linux 6.7.
- On Linux, Landlock can't keep a process from changing the permissions, owner or times of files it can't write, such as making `~/.ssh` readable by every user. A mount namespace with the rest read-only would.
- On macOS, a build script that keeps replacing one of its folders with a link, as it can, could win a race with Tarkka's check before it writes there or makes a link there, leading the write, or the removal of what's in the way, to wherever the link leads. Doing these through an open handle to the folder's parent would end that.
- On Linux, rust-analyzer doesn't start for a pull request while Cargo settings above the cache folder may hold a secret. A mount namespace could hide them, but Ubuntu keeps apps from making one.
- A server outside Tarkka's sandbox could analyze a repository the user hasn't trusted, which isn't allowed yet.
