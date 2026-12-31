# Glossary

Words that mean something specific in Tarkka, or that could mislead you if you know them from GPUI or from testing. Look one up when you need it.

| Term | Meaning |
|---|---|
| Model | An entity in `model` that holds app state and reaches the disk, Git and the rest through a backend. Not GPUI's old `Model<T>`, which is now `Entity<T>`. |
| View | An entity in `ui` that implements `Render`. It reads models and owns its view state. |
| Component | A reusable piece in `components`, usually `RenderOnce`. It takes props and reports changes through callbacks. It may keep temporary UI state such as open or hovered, but never sees a model. |
| Mock | A view or component drawn in one named state from fixtures. Mock as in mockup, not a test double. |
| Gallery | One mock of a component that shows all its states in a labeled grid. |
| Atlas | An image of every mock of one subject in a numbered grid. A gallery is one mock, and an atlas is made from several. |
| Mock browser | The screen in `cargo demo` that lists every mock and opens any of them in the window. |
| Fixture | Fixed sample data for mocks, tests and `cargo demo`, in `model` behind its `fixtures` feature. The website's sample project is in `website_demo`. |
| Fake | A test double for a backend, such as `FakeGit`, which answers from fixtures. Never called a mock. |
| Contract | The checks every backend of a trait must pass, the real one and its fake alike. |
| Flow | A test in `crates/ui/tests/flows` that does what a user does in a whole window, by keys and clicks. |
| Notice | What Tarkka tells the user about how something went: a success, warning or error, tagged with where it came from. It shows on the control it's about, or as a toast and in the badge's list. |
| Document | A changed file open in the main view, in `model`: its text and the committed text it's compared with. |
| Tab | Something open in the main view: a file, or a view of another kind such as the terminal. |
| Half | One side of the main view once it's split, with its own tabs and editor. There are only ever two. A pane is something else: one of the three columns a conflicted file shows in. |
| Trusted repository | One the user lets Tarkka run code from, such as its build scripts and Git hooks. Tarkka only reads any other. |
