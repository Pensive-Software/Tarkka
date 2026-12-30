---
name: pooled-thread
description: Start a new thread or agent for Tarkka work in a pooled worktree, which keeps its build from earlier tasks, or queue it until one is free. Also starts queued tasks.
disable-model-invocation: true
---

# Pooled thread

A fresh worktree builds Tarkka from scratch and stays on disk until someone deletes it. `script/worktree` keeps a few worktrees, called slots, and hands them out again, so a new thread starts with a warm build. CONTRIBUTING.md explains the pool. When every slot is taken, tasks wait in a queue and start as slots free up.

The steps say what to do, not which tool does it. Use whatever your environment has for starting a thread in a folder, looking up a thread, and scheduling a later check.

## Starting a thread

1. Run `script/worktree claim <branch>` from the repo root, with a branch name for the task. For work that builds on an unmerged branch, add that branch as the base: `script/worktree claim <branch> <base>`. It prints the slot's path.
2. If every slot is taken, free slots as below and claim again. If none frees up, queue the task as below and stop. Don't fall back to a fresh worktree.
3. Launch the thread into the slot as below.

## Launching into a slot

1. Start a thread with the task's title and brief, working in the slot's path on its branch. It works in the slot as it is, never in a worktree of its own. If the launch fails, run `script/worktree release <path>`.
2. Run `script/worktree own <path> <id>` with an id that names the new thread, so a later check can tell when it's gone.

End the brief with how to give the slot back, because nothing else tells the thread that it's in one:

> This checkout is a slot in a pool of worktrees. When the user says the work is done, run `script/worktree release`. It keeps the branch, so delete the branch after that if its pull request has merged. Then start any queued tasks, as `.agents/skills/pooled-thread/SKILL.md` says.

If your environment can't start a thread in a folder, give the user the slot's path, its branch and the brief, so they can start one there.

## Freeing slots

Run `script/worktree list`. A claimed slot is done when its branch's pull request has merged or its owner is gone, such as a thread that no longer exists or is archived. Check both with whatever your environment can see, but not `git branch --merged`, which misses branches merged by rebase, and release each done slot with `script/worktree release <path>`. Leave a slot you can't tell about. A thread that comes back to a merged branch claims a slot again. `release` refuses a slot with uncommitted changes, so leave those for the user.

## Queueing a task

1. Pipe the task to `script/worktree queue <branch> [<base>]`: the thread title on the first line, then the brief.
2. Schedule a check titled "Start queued Tarkka tasks" to run once, about 15 minutes from now, with the prompt "Start queued Tarkka tasks, as `.agents/skills/pooled-thread/SKILL.md` says." It gives the path because an agent can't start this skill by name. Keep to one check: skip this step if one is already coming, and reuse a finished one over adding another. If your environment can't schedule, ask the user to have queued tasks started once a slot frees up.
3. Tell the user the task is queued and its place in line.

## Starting queued tasks

Do this when the scheduled check runs, and after you release your own slot.

1. Free slots as above.
2. Run `script/worktree next` until it prints nothing, which means the queue is empty, or fails because every slot is taken. Each time, it prints the slot's path, the branch, the title and then the brief. Launch the thread into the slot as above. If the launch fails, queue the task again.
3. If `script/worktree list` still shows queued tasks, schedule the check again as in Queueing a task.
4. Reply with a link to each thread you started.
