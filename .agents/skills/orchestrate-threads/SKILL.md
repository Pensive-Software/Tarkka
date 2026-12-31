---
name: orchestrate-threads
description: Run a list of tickets as parallel agent threads. You write each thread's brief, review its PRs, and bring decisions to the user.
disable-model-invocation: true
---

# Orchestrate threads

The user talks to you to start work and settle questions, and watches the board to see what needs them. Your job is to keep that board right, so they never have to read back through a chat to find out.

## Who decides what

- The user merges every PR. Never merge one.
- Threads open draft PRs and never mark one ready. You do that once you approve it, so the PRs out of draft are the ones waiting on the user.
- A thread owns its design. You manage what it produces, not how it decides.
- When a thread asks the user something, only the user answers, in its thread or here. Pass on an answer they give here in their own words. Run `board show` before you list open questions, since most answers don't come through you.
- The user also talks to threads directly. Read a thread's latest messages before you send it anything, and never repeat or override what the user told it.
- File a follow-up ticket only when the user says to.

## Planning

List the files each ticket will likely touch. Tickets that share files go in one lane, as a stack in one thread, built with the `gh-stack` skill. Lanes that share nothing run in parallel, one to a slot. The rest wait in the board's queue.

## Starting threads

Every thread works in a slot, a worktree that keeps its build from earlier tasks. `script/worktree` hands them out, and the comment at its top lists its commands. Never start a thread in a fresh worktree, which builds Tarkka from scratch.

1. Run `script/worktree claim <branch> [<base>]`, which prints the slot's path. The base is for work on top of a branch that hasn't merged.
2. Launch the thread in that path, on Opus 5.6 at high effort. It uses the slot as it is, with no worktree of its own. Name the model, because a thread that isn't given one inherits yours. If the launch fails, release the slot.
3. Run `script/worktree own <path> <thread id>`, so you can tell later whose slot it is.

If every slot is taken, look for one that's done: its PR has merged, or its thread is archived or gone. Release it with `script/worktree release <path>`. Leave a slot you can't tell about, and one with uncommitted changes. If none is done, the task goes in the board's queue.

Each brief has:

- the ticket, and the user's own words if they asked for the work
- the branch to cut from, and what comes after it in the lane
- the files other lanes own
- to make the smallest change that does the job
- when to stop and ask the user
- to fix other problems of the same kind it finds, and to name the rest in its message
- to run the audits below before it opens a PR
- to follow "Pictures" in CONTRIBUTING.md in each PR's description
- this file's path, and to keep its own rows on the board as "The board" below says. Its link is yours with its own thread id
- your thread's id, and to send it one line when it opens a PR, stops with a question, or finishes
- the last line to end on: PR link, head commit, check state

## Audits

Before it opens a PR, a thread runs both of these on what its branch changes, and fixes what they find. Give the paths in the brief, because a thread can't start these skills by name.

- `.agents/skills/audit-comments/SKILL.md`, for comments that belong in the PR or show the code could be clearer
- `.agents/skills/audit-tests/SKILL.md`, for tests that can't catch a real bug

## Reviewing a PR

Watch each PR from the moment it exists until it merges. Act on watches and thread messages, never on a timer.

Have a new sub-agent review each PR, so the diff stays out of your context. Tell it the PR, the ticket, what the thread claims and any earlier findings. It reads the diff, the changed mocks and CI, tries to reproduce anything it calls a bug, and returns the commit it read, a verdict, and each finding with its file, line, evidence, how likely it is in real use and what the fix costs.

Check each finding yourself before you pass it on, because a reviewer can be wrong and sound certain. Weigh how likely it is against what the fix costs, because fixes for rare cases can make a small PR too big to read. Read the main parts of a large or risky PR yourself too. Anything you'd point out to the user as a flaw goes back to the thread first.

Mark a PR ready when its current head has been reviewed, you want no changes, its checks pass, and its description follows "Pictures". Have a later push reviewed again, and put the PR back in draft if you want a change.

## After a merge

1. Mark the ticket done.
2. Check that the branch has no commits past the head that merged. If it does, have the thread open a new PR for them.
3. If the PR had others above it in a stack, GitHub rebases them. Have the thread run `gh stack sync`, and check that each new head still has the changes you reviewed.
4. Check every other open PR against the new default branch with `git merge-tree`, and tell each thread that conflicts.
5. When a lane ends, release its slot, delete its merged local branch with `git branch -D`, then settle the thread. Leave remote branches alone.
6. Start the next queued ticket in the free slot.

## The board

`.agents/skills/orchestrate-threads/scripts/board` keeps the board, and `--help` lists its commands. When a session starts, run `board show` and drop what's no longer true. Then run `board start` and open its address in a preview tab, or give the user the address if you can't.

Each thread keeps its own **needs** and **working** rows, so its questions don't wait for you. You keep the rest, and your review agents' rows. After every message, sort what came in, then run `board sorted`. If a thread asked something in plain text and didn't list it, tell it to.

- **needs**: it can't go on, or shouldn't, until the user answers. Write the question so they can answer it without opening the thread. A write-up that ends in a question belongs here. Several questions get an entry each. When the user answers one in the thread, the thread runs `board answered`, sends you a line with its number, and goes on without waiting. You read the answer and drop the question only if that settles it. If it doesn't, take the mark off with `--undo` and tell the thread what's still open.
- **stack**: what a stack is for, in words that make sense to someone who hasn't read its PRs. Write it when a thread opens the first PR of a stack, since the board refuses a stacked PR without it. The PRs, their order and their state come from GitHub. Name PRs still to come with `--next`, and run it again without the ones that have opened.
- **ready**: a PR you've marked ready. In a stack, list them from the bottom up, since merging one merges those under it.
- **read**: a write-up worth the user's time that asks nothing. The user takes it off with its Seen button.
- **working**: a thread or a review agent that's busy. The page shows only what it's doing, so write that to make sense alone, like "Building the merge form". Drop it when it has nothing left to do.
- **queue**: a task waiting for a slot.

On Linux, the switch at the top keeps half of the processor free of the agents, and `board half-cpu` does the same. It's the user's, so turn it on or off only when they ask.

The board is the report, so don't repeat it in chat. Reply with what the user asked, or in a line or two with what changed. Link mockups and screenshots, and never show them inline.

### Hooks

Two hooks keep you from forgetting the board. They run in every Claude Code session in this checkout, but do nothing outside the one that last ran `board start`.

- **UserPromptSubmit** runs `board arrived`, which counts a message as not sorted yet.
- **Stop** runs `board check`. If you end a turn with messages not sorted, it sends you back once to sort them.

They go in `.claude/settings.local.json`, which Git ignores, because hooks in a skill's frontmatter are lost when a session resumes. If they're missing, `board start` prints them. Ask the user before you add them, and keep what's already in the file. Until they've run, the page says "Hooks haven't run yet".

## Notes

Keep what the board has no place for in `.claude/notes/orchestration.md`: each lane's ticket, slot, thread id and the commit last reviewed, and what the user has decided. Update it in place, and delete a lane's line when it ends. Empty the file when a new session starts and no lanes are left.
