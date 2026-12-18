---
name: orchestrate-threads
description: Run a list of tickets as parallel agent threads. You write each thread's brief, review its PRs, and bring decisions to the user.
disable-model-invocation: true
---

# Orchestrate threads

## Who decides what

- The user merges every PR. Never merge one.
- Threads open draft PRs and never mark one ready. You mark a PR ready once you approve it, so the PRs out of draft are the ones waiting on the user.
- A thread owns its design. You manage what it produces, not how it decides.
- When a thread asks the user something, only the user answers. Bring the question with your recommendation and wait. Don't tell the thread to start any part of it.
- The user also talks to threads directly. Read a thread's latest messages before you send it anything, and never repeat or override what the user told it.
- File a follow-up ticket only when the user says to.

## Planning

List the files each ticket will likely touch. Tickets that share files go in one lane, as a stack in one thread. Lanes that share nothing run in parallel, up to the pool size. The rest wait in a queue.

## Starting threads

Start every thread on Opus 5.5 at high effort, whatever model you're running on. Name the model in the launch, because a thread that isn't given one inherits yours.

## Briefs

Each brief has the ticket text, what comes after it in the lane, which files other lanes own, when to stop and ask the user, and the last line to end on: PR link, head commit, check state.

Each brief also tells the thread to run `.agents/skills/audit-tests/SKILL.md` on the tests its branch adds or changes before it opens the PR, apply the verdicts itself, and put one line in the PR on what kinds of tests it dropped or renamed and why. No table.

Each brief also gives your thread's id, and tells the thread to send you one line with its PR link when it opens a PR, when it stops with a question for the user, and when it finishes.

## When you act

You act when something changes, never on a timer. Watch each lane PR from the moment it exists (`watch_pull_request`, `until: checks`), and keep the watch after you mark it ready. It wakes you when checks finish, when a comment or conflict arrives, and when the user merges, which starts the steps in After a merge. A thread's message covers what a watch can't see: a new PR, a question for the user, and a finished lane.

## Reviewing a PR

Read the diff and any changed mocks yourself. Check the thread's claims against CI, including which platforms the run built. Send feedback only when you want a change. Before you call something a bug, reproduce it.

You approve a PR when you've read its current head, want no changes and its checks pass. Mark it ready for review then. If checks are still running once you've read the head and want no changes, wait on them in the same turn and mark it ready when they pass. Don't leave it for a later wake. Review a later push again, and put the PR back in draft if you want a change.

## After a merge

1. Mark the ticket done.
2. Compare the PR's merged head with the branch's head on the remote. If the branch has commits past it, they didn't land. Tell the thread to open a new PR for them.
3. Check every other open PR against the new default branch with `git merge-tree`. Tell each thread that conflicts to merge the default branch in with a merge commit.
4. When a lane ends, have the thread release its worktree and delete its merged local branch, then settle the thread. Leave branches on the remote alone and never ask the user about them.
5. Start the next queued ticket in the free slot.

## Reporting

Every report is the whole board, so the newest one is enough on its own. Start with one line on what changed since the last report. Then three short lists: ready to merge, needs you, in progress. List every open item each time, including the ones that haven't changed. One line per item, and every item links its PR or thread. Don't retell what a thread said. When a thread asks the user something, link the thread and give your recommendation in one line: if you agree with all of its picks, say only that. Name a pick only when you disagree with it or want it looked at. Show mockups inline.

Report when something needs the user or a batch of work finishes. A wake that changes nothing the user must act on gets no report.

## Keeping state

Keep one line per lane in `.claude/notes/orchestration.md`: ticket, thread, PR, the commit you last reviewed, and what you're waiting on. Update it in place, so any wake can pick up from it.
