# Conflicts

Why Tarkka settles conflicts the way it does. The flows `conflict_screen`, `rebase_screen` and `conflicts` show what it does.

## Git's index is the only record

A file is settled when Git's index says so. Tarkka never works that out from the file's text, and keeps no list of its own. A list would be easier, but two records can disagree, and then the app shows a file as settled that Git won't commit.

Git keeps both sides of a settled file until the next merge starts, or until a rebase goes on to its next commit. That's how a settled file can be listed and reopened. The record outlives the merge commit, so on its own it means nothing.

Popping a stash that conflicts leaves nothing in progress as Git sees it. Tarkka treats the conflicts as in progress while Git also has `AUTO_MERGE`, the tree it merged them into, which goes with a commit. A clean pop writes that tree too, but clears the record.

Git doesn't record which side was picked. Tarkka remembers answers only while it runs, so a text file settled before that has Start over instead.

## Two places to settle

The conflict screen takes every conflict: a merge's, a rebase's, and those a stash left. The main view can also settle a file opened there, where Mark resolved stages it.

## Choices

- **Both sides need an answer.** Leaving one out is then a choice someone made. A setting lets one click answer both, and it's off by default.
- **Nothing moves on by itself.** Space takes the next step but never commits, so holding it down can't finish a merge. Finishing never pushes.
- **Changes never stages a file the merge or rebase stopped on.** Staging is how Git records a conflict as settled, so a stray click there would settle it.
- **What the merge brought in stays staged.** Without it, the merge commit would drop the other branch's work, and Git would still count that branch as merged. A rebase wouldn't go on.
- **Abort asks first, and Start over doesn't.** Cmd Z takes back Start over. Nothing takes back Abort.
- **A rebase keeps Git's names for the sides.** Theirs is the user's own commit, which reads backwards, but other tools say the same. The screen adds "your commit" beside it.
- **A stash's conflicts end in Done, with no Abort.** Git keeps nothing to put back, and `git reset --merge` would throw away work staged before the pop.
- **A rebase can't step back to an earlier commit.** Git keeps nothing to reopen it from, so only Abort undoes one.
