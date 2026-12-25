# Conflicts

How Tarkka settles the files a merge stops on, and why it works that way.

## Git's index is the only record

A file is settled when Git's index says so. Tarkka never works that out from what's in the file, and never keeps a list of its own. Two records can disagree, and then the app shows a file as settled that Git won't commit, or the other way round.

- **Left to settle.** The index holds up to three sides of the file: what both branches started from, ours and theirs.
- **Settled.** The index holds one version of it, which the merge commit takes. Staging the file settles it, and so does deleting it.

Git keeps the sides of a settled file until the next merge starts. `Merging::conflicted` uses them to list every file the merge stopped on, so a settled file stays on that list even when it ends up as the branch had it and nothing about it is uncommitted. `GitBackend::reopen_conflict` puts them back, which makes the file conflicted again and leaves its text on disk alone.

That record outlives the merge commit, so it only means something while a merge is in progress.
