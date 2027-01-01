# Conflicts

Why Tarkka settles conflicts the way it does. The flows `conflict_screen`, `rebase_screen` and `conflicts` show what it does.

## Git's index is the only record

A file is settled when Git's index says so. Tarkka never works that out from the file's text, and keeps no list of its own. A list would be easier, but two records can disagree, and then the app shows a file as settled that Git won't commit.

Git keeps both sides of a settled file until the next merge starts, or until a rebase goes on to its next commit. That's how a settled file can be listed and reopened. The record outlives the merge commit, so on its own it means nothing.

A cherry-pick or a revert that conflicts is in progress until it's committed or ended, and Git names its commit until then. Popping a stash that conflicts leaves nothing in progress as Git sees it. Once a cherry-pick's conflicts are settled, it's in progress for as long as Git names its commit. Once a revert's or a stash's are, Tarkka still treats them as in progress while Git names the commit, or a stash in the list has the versions Git kept, and `AUTO_MERGE`, the tree Git merged, is there. That tree goes with a commit. A clean pop writes it too, but clears the record. A rebase that drops its last commit leaves both behind, so conflicts that nothing is known to have left end with the last one settled.

Git doesn't record which side was picked. Tarkka remembers answers only while it runs, so a text file settled before that has Start over instead.

## One place to settle

The conflict screen takes every conflict: a merge's, a rebase's, and those left by a stash, a cherry-pick or a revert. The main view shows a file's conflicts to read and edit around, and Resolve there opens the screen at that file. It could settle a file itself once, which meant two sets of answers to keep the same.

## Choices

- **Both sides need an answer.** Leaving one out is then a choice someone made. A setting lets one click answer both, and it's off by default.
- **Nothing moves on by itself.** Space takes the next step but never commits, so holding it down can't finish a merge. Finishing never pushes.
- **Changes never stages a file the merge, rebase or cherry-pick stopped on.** Staging is how Git records a conflict as settled, so a stray click there would settle it.
- **What the merge brought in stays staged.** Without it, the merge commit would drop the other branch's work, and Git would still count that branch as merged. A rebase wouldn't go on.
- **Abort asks first, and Start over doesn't.** Cmd Z takes back Start over. Nothing takes back Abort.
- **A rebase keeps Git's names for the sides.** Theirs is the user's own commit, which reads backwards, but other tools say the same. The screen adds "your commit" beside it.
- **A stash's conflicts end in Done, with no Abort.** Git keeps nothing to put back, and `git reset --merge` would throw away work staged before the pop.
- **A revert ends in Done too, and not in a commit.** Another program may have started it, so the commit is left to the user, with Git's message for it in the commit box. Done ends it in Git too, which won't switch branches while one is open. A run of several stays open, since ending it would drop the ones still to come.
- **A cherry-pick ends in its commit.** Git takes the original author and date from the open cherry-pick, so a commit made after ending it would be in the user's name. Git's message can be changed first, as for a merge, and a run of several goes on to the next commit, as a rebase does.
- **Tarkka doesn't pick up a run that stopped at no commit.** Git names none when a file is in the way or the commit is a merge, and would leave that one out if it just went on. Only a terminal can go on from there, and the error says how. Listing the commit again in Git's own file worked, until something else was committed in between.
- **Only a revert that Tarkka started since it last opened can be aborted.** `git revert --abort` would throw away work staged before it too. Tarkka remembers what was staged when it started one, so it can put back only the files the revert changed.
- **Done only drops a stash that Tarkka popped since it started.** The conflicts look the same after `git stash apply`, which means to keep it, and Git doesn't say which was run. It's kept too when not all of it came back.
- **A rebase can't step back to an earlier commit.** Git keeps nothing to reopen it from, so only Abort undoes one.
