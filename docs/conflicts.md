# Conflicts

How Tarkka settles the files a merge stops on, and why it works that way.

## Git's index is the only record

A file is settled when Git's index says so. Tarkka never works that out from what's in the file, and never keeps a list of its own. Two records can disagree, and then the app shows a file as settled that Git won't commit, or the other way round.

- **Left to settle.** The index holds up to three sides of the file: what both branches started from, ours and theirs.
- **Settled.** The index holds one version of it, which the merge commit takes. Staging the file settles it, and so does deleting it.

Git keeps the sides of a settled file until the next merge starts. `Merging::conflicted` uses them to list every file the merge stopped on, so a settled file stays on that list even when it ends up as the branch had it and nothing about it is uncommitted. `GitBackend::reopen_conflict` puts them back, which makes the file conflicted again and leaves its text on disk alone.

That record outlives the merge commit, so it only means something while a merge is in progress.

## The conflict screen

`project/conflict_screen` in `ui` shows the files a merge stopped on, in place of the whole window. The card in Changes opens it, and so does picking one of those files there. Esc goes back, and the screen keeps what was answered until the merge ends.

- **A conflict is answered once both of its sides are.** Each side is accepted or dismissed, so leaving one out is always a choice someone made.
- **The last answer settles its file.** Tarkka saves the file, then stages it. Taking an answer back makes the file conflicted in Git again, with the conflict as Git left it. Cmd Z takes back the last answer, whichever file it's in.
- **A file one side deleted is one conflict over all of it.** Accepting a side dismisses the other, since the file is either kept or deleted. Accepting the side that deleted it deletes the file, and taking that back restores it with the text it had.
- **Nothing moves on by itself.** The next step gets a green border once its file is settled, and waits to be taken. Space takes it and Shift Space goes back.
- **A step finishes its file before it leaves it.** From an answered conflict it goes to one left in the same file, even one above. A conflict that isn't answered can be skipped, and comes round again.
- **Keys mean text while the result has the keyboard.** Space types a space there. Esc hands the keys back to the steps, and a second Esc leaves.

No ring in Changes stages or unstages a file the merge stopped on. Clicking one opens the screen at that file, and staging or unstaging everything leaves those files alone. A file with no conflict to answer, such as one put right in another program, has Mark resolved on the screen instead.

Rebases, stashes and cherry-picks still settle their conflicts in the editor.
