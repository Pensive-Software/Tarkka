# Architecture

Tarkka is a Cargo workspace, and its crates are its layers. A crate can only use the ones its `Cargo.toml` names, so the compiler keeps the layers apart.

`ui` draws what the models in `model` hold. A model reaches Git, the disk and other programs through traits, which the backend crates implement. Only `tarkka` sees both `ui` and the backends, and it picks the ones the app runs on.

| Crate | Job |
|---|---|
| `tarkka` | The app. Opens the window and gives each model its backend. |
| `ui` | Views: the screens and panels, which read models. |
| `components` | Building blocks that render from props and the theme. |
| `model` | Application state, and the traits that backends implement. |
| `git`, `github`, `config`, `lsp`, `pty`, `update` | The backends: the `git` command, GitHub's API, Tarkka's own folders on disk, language servers, the user's shell, and updates to Tarkka itself. |
| `plugin`, `plugin-protocol` | Plugins: finding them, running their WebAssembly in a process of its own, and the API they're built against. See [plugins.md](plugins.md). |
| `sandbox` | Runs a program that can read only the folders it's given and reach no network, as language servers do on a pull request, and plugins the user hasn't trusted do always. See [sandbox.md](sandbox.md). |
| `svg` | Draws each SVG file in a process of its own, which ends when a file takes too much. |
| `disk` | File reads and writes that `git`, `config` and `lsp` share. |
| `theme`, `settings` | Color, type and spacing roles, and the settings each crate declares. |
| `text`, `language`, `markdown` | Text snapshots, syntax and Markdown. None of them knows GPUI or does I/O. |
| `grammars` | The Tree-sitter grammars, apart from `language` so that test binaries don't link 150 MB of tables. |
| `mock` | Renders named mocks without a window. |
| `website_demo` | The sample project that the website's demo opens, which only `ui`'s mocks use. |
| `assets` | Files bundled into the app, such as icons. |

How one part works is in the comment at the top of its module.

## Rules

Clippy enforces many of these, and its message says what to use instead. When one doesn't fit, add an `#[expect]` that says why.

### Layers

- **Views never do I/O.** They ask a model to. That includes the clock, the environment and randomness, so any view can render from fixed data.
- **Components never see models.** They take props, and every state they can show can be set through those, so a mock needs no input to show it.
- **A model calls its backend through `model::Backend`.** Backends block, so it runs them off the UI thread. It also reports each failure to the notices, so no caller can lose one. A control that shows the failure itself holds a claim on it, which stops the toast.
- **Every backend of a trait passes the same contract,** the fake's included, in `model::fixtures::contract`. That's what lets a test trust the fake.
- **Nothing in a repository the user hasn't trusted runs.** Its config, hooks and build scripts could be anyone's. Run Git in an existing repository through `Projects::call_git`, which checks that it's still the trusted one just before giving the call its `Trust`. Calls that could run its hooks fail unless it's trusted.
- **Each crate declares the settings it reads,** and code reads and changes a setting through its declaration.

### How it looks

- **Colors are roles that a theme file sets.** Views and components never work one out. Use a role that exists before you add one. A new role needs a job that several features share, or a built-in theme that has to set it apart from the role it would follow. Name it for that job, not for a feature. A role that follows another is worked out in `crates/theme/themes/blank.toml`. `theme::faded` is the one way around this, for a strength a setting decides or the clear end of a fade.
- **Sizes use `theme::dp`,** so the interface scales with the zoom. GPUI's own spacing methods, such as `gap_1`, already do.

### Mocks and tests

- **A new component ships with its gallery.** A new view ships with mocks for the states that change the screen, usually empty, loading, error and a typical case.
- **Mocks go in a `mocks.rs` under the file they show,** along with any method that only mocks call. They're behind a `mocks` feature, so they never ship.
- **Only flows build the whole window.** They're in `crates/ui/tests/flows`, and go through `ui`'s public API with keys and clicks. Every other test builds the smaller view it tests.

## The browser build

`tarkka` also builds for the browser, which has no Git, config folder, language servers or shell. It opens the sample projects on fakes instead, and it's always a demo, never a release. It has no Tree-sitter grammars either, so it highlights only Java.

`script/website-demo` builds the one [the website](https://pensivesoftware.net/tarkka) runs. That one highlights the sample projects' languages too, and has no way to the mock browser. The website opens it on the `website/*` mocks, so changing their names or their sample project changes the site.
