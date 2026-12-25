# Conflicts

How Tarkka settles the files a merge or a rebase stops on, and why it works that way.

## Git's index is the only record

A file is settled when Git's index says so. Tarkka never works that out from what's in the file, and never keeps a list of its own. Two records can disagree, and then the app shows a file as settled that Git won't commit, or the other way round.

- **Left to settle.** The index holds up to three sides of the file: what both branches started from, ours and theirs.
- **Settled.** The index holds one version of it, which the commit takes. Staging the file settles it, and so does deleting it.

Git keeps the sides of a settled file until the next merge starts, or until a rebase goes on to its next commit. `InProgress::conflicted` uses them to list every file Git stopped on, so a settled file stays on that list even when it ends up as the branch had it and nothing about it is uncommitted. `GitBackend::reopen_conflict` puts them back, which makes the file conflicted again and leaves its text on disk alone. `GitBackend::restart_conflict` puts the text back too, as Git left it.

That record outlives the merge commit, so it only means something while a merge or a rebase is in progress. Reopening a file after that fails, or it would be conflicted with nothing left to finish.

## The conflict screen

`project/conflict_screen` in `ui` shows the files a merge or a rebase stopped on, in place of the whole window. A merge or a pull that stops opens it. Opening a repository that's already stopped shows Changes instead, where the card opens the screen, and so does picking one of those files. Esc goes back, and the screen keeps what was answered until the merge ends, or the rebase goes on.

- **A conflict is answered once both of its sides are.** Each side is accepted or dismissed, so leaving one out is always a choice someone made.
- **One click can answer both.** With the "Accepting dismisses the other side" setting, which is off by default, accepting a side dismisses the one that waits. That one keeps its arrow, so another click keeps both, and Cmd Z takes back everything one click answered.
- **The last answer settles its file.** Tarkka saves the file, then stages it. Taking an answer back makes the file conflicted in Git again, with the conflict as Git left it. Cmd Z takes back the last answer, whichever file it's in.
- **A file one side deleted is one conflict over all of it.** Accepting a side dismisses the other, since the file is either kept or deleted. Accepting the side that deleted it deletes the file, and taking that back restores it with the text it had.
- **A narrow window stacks the sides.** Without room for three panes, ours goes over theirs in the file itself, with the same arrows. The empty line to type on is over both. A file one side deleted looks the same, and says so in place of that side's lines.
- **A file that isn't text is one conflict too.** A picture shows as itself on each side, and any other file as its size. Only one side can stay, so accepting one dismisses the other and writes the file as that side has it. A file put there in place of either shows in the result, where Mark resolved keeps it, and Cmd Z brings it back after an answer went over it.
- **Your own text goes over the conflict.** The result of an unanswered conflict has an empty line to type on. What's typed there is kept in the file right over the conflict's markers, and answers neither side. It stays when the conflict is settled, over whatever was accepted, so dismissing both sides leaves only that text. The editor remembers which lines those are. After a restart they're plain lines over the conflict, and still in the file.
- **Nothing moves on by itself.** The next step gets a green border once its file is settled, and waits to be taken. Space takes it and Shift Space goes back.
- **A step finishes its file before it leaves it.** From an answered conflict it goes to one left in the same file, even one above. A conflict that isn't answered can be skipped, and comes round again.
- **Keys mean text while the result has the keyboard.** Space types a space there. Esc hands the keys back to the steps, and a second Esc leaves.
- **The last step commits the merge.** It takes Cmd Enter or a click, never Space, so holding Space down can't commit. It never pushes. The message is Git's, unless one was typed in the commit box for this merge. One that was there before the merge stopped is for another commit, and stays.
- **The commit takes the files as they show.** A settled file is staged again each time it's saved, and the commit saves what's left first. If a file can't be saved, nothing is committed. Nothing on the screen changes an answer while Git commits or aborts.
- **Abort asks before it throws answers away.** It drops the edits that weren't saved too, so a late save can't write them over the files Git put back.

No ring in Changes stages or unstages a file Git stopped on. Clicking one opens the screen at that file, and staging or unstaging everything leaves those files alone. A file with no conflict to answer, such as one put right in another program, has Mark resolved on the screen instead.

A file the merge brought in without a conflict stays staged too, with a faded ring that says it's part of the merge. Unstaged, the merge commit would leave out what the other branch did to it, and Git would still count that branch as merged. Edits made to it since can be staged. `FileChange::merged_in` marks these files. Git doesn't record them, so `merge::brought_in` works them out from what each branch changed since the two split. One it can't tell keeps a ring that works. A rebase holds what the stopped commit brought in the same way, worked out from what that commit changed, since Git won't go on with any of it unstaged.

### Rebases

A rebase makes the branch's own commits again on top of another, and can stop on each. The screen settles one stop at a time, and the rest of its rules are the merge's.

- **The commits are over the files.** The ones made again have a check, and the one that stopped is marked. `Rebasing::commits` lists them.
- **The last step goes straight to the next stop.** It says "Continue rebase", or "Finish rebase" on the last commit. Commits that don't conflict go by without stopping. The screen keeps the last stop's files until Git stops again, since other reads can find it between two commits, with nothing conflicted.
- **A commit that's been made again stays that way.** Back and Cmd Z only reach what the commit that shows stopped on, since Git keeps nothing to reopen of the one before. Abort puts the whole branch back, and its question says the answers go too.
- **Theirs is the user's own commit.** Git builds on the other branch, so ours is that branch. The screen keeps Git's names, which other tools use too, and says "your commit" beside theirs.
- **Each commit keeps its own message.** The commit box isn't used.
- **A commit Git refuses shows Changes.** Nothing conflicts when an untracked file is in the way of one, so there's nothing to settle here. Continue rebase in Changes tries it again.

### Files with no answer to take back

Tarkka only keeps answers while it runs, and other programs settle files too. Start over covers what's left: it puts the file back the way the merge left it, whatever became of it since. It doesn't ask first, because Cmd Z brings back what the file had, settled again if it was.

- **Put right in another program.** The file has no conflict left and Git still waits. Mark resolved settles it as it is.
- **Markers left behind.** They turn amber, count as stops for the steps, and keep the file from settling itself. Once they're deleted, Mark resolved shows. A lone `=======` isn't counted, since Markdown underlines headings with it.
- **Settled earlier.** Git remembers that the file had a conflict and not which side was picked. A file one side deleted does say: it's there or it isn't, so its arrows show that answer. So does one that isn't text, which is the same as the side it came from.
- **Gone from the disk.** The file might have been deleted by mistake, so the screen says so and settles nothing. Delete it makes that the merge's answer.

Stashes and cherry-picks still settle their conflicts in the editor.
