---
name: orchestrate-threads
description: Run a list of tickets as parallel agent threads. You write each thread's brief, review its PRs, and bring decisions to the user.
disable-model-invocation: true
---

# Orchestrate threads

## Who decides what

- The user merges every PR. Never merge one.
- Threads open draft PRs and never mark one ready. You do that once you approve it, so the PRs out of draft are the ones waiting on the user.
- A thread owns its design. You manage what it produces, not how it decides.
- When a thread asks the user something, only the user answers. Bring the question with your recommendation and wait.
- The user also talks to threads directly. Read a thread's latest messages before you send it anything, and never repeat or override what the user told it.
- File a follow-up ticket only when the user says to.

## Planning

List the files each ticket will likely touch. Tickets that share files go in one lane, as a stack in one thread, built with the `gh-stack` skill. Lanes that share nothing run in parallel, one to a slot. The rest wait in a queue in your notes.

## Starting threads

Every thread works in a slot, a worktree that keeps its build from earlier tasks. `script/worktree` hands them out, and the comment at its top lists its commands. Never start a thread in a fresh worktree, which builds Tarkka from scratch.

1. Run `script/worktree claim <branch> [<base>]`, which prints the slot's path. The base is for work on top of a branch that hasn't merged.
2. Launch the thread in that path, on Opus 5.6 at high effort. It uses the slot as it is, with no worktree of its own. Name the model, because a thread that isn't given one inherits yours. If the launch fails, release the slot.
3. Run `script/worktree own <path> <thread id>`, so you can tell later whose slot it is.

If every slot is taken, look for one that's done: its PR has merged, or its thread is archived or gone. Release it with `script/worktree release <path>`. Leave a slot you can't tell about, and one with uncommitted changes. If none is done, the task waits in your queue.

Each brief has:

- the ticket, and the user's own words if they asked for the work
- the branch to cut from, and what comes after it in the lane
- the files other lanes own
- when to stop and ask the user
- to fix other problems of the same kind it finds, and to name the rest in its message
- to run the audits below before it opens a PR
- your thread's id, and to send it one line when it opens a PR, stops with a question, or finishes
- the last line to end on: PR link, head commit, check state

## Audits

Before it opens a PR, a thread runs both of these on what its branch changes, and fixes what they find. Give the paths in the brief, because a thread can't start these skills by name.

- `.agents/skills/audit-comments/SKILL.md`, for comments that belong in the PR or show the code could be clearer
- `.agents/skills/audit-tests/SKILL.md`, for tests that can't catch a real bug

## Reviewing a PR

Watch each PR from the moment it exists until it merges. Act on watches and thread messages, never on a timer.

Read the diff and any changed mocks yourself, and check the thread's claims against CI. Before you call something a bug, reproduce it. Anything you'd point out to the user as a flaw goes back to the thread first.

Mark a PR ready when you've read its current head, want no changes and its checks pass. Review a later push again, and put the PR back in draft if you want a change.

## After a merge

1. Mark the ticket done.
2. Check that the branch has no commits past the head that merged. If it does, have the thread open a new PR for them.
3. If the PR had others above it in a stack, GitHub rebases them. Have the thread run `gh stack sync`, and check that each new head still has the changes you reviewed.
4. Check every other open PR against the new default branch with `git merge-tree`, and tell each thread that conflicts.
5. When a lane ends, release its slot, delete its merged local branch with `git branch -D`, then settle the thread. Leave remote branches alone.
6. Start the next queued ticket in the free slot.

## Reporting

Report when something needs the user or a batch finishes, not on every wake. Every report is the whole board in three short lists: ready to merge, needs you, in progress. One line per item, with a link. For a thread's question, add your recommendation in one line. Link mockups and screenshots, and never show them inline.

## Keeping state

Keep one line per lane in `.claude/notes/orchestration.md`: ticket, thread, PR, the commit you last reviewed, and what you're waiting on. Update it in place, and delete a lane's line when it ends.
