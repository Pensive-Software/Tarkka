---
name: audit-comments
description: Find comments that shouldn't stay in the code, because the code already says it, another comment does, or only a PR reviewer needs it. Use on the comments a change adds, or on any directory's comments when asked.
disable-model-invocation: true
---

# audit-comments

Comments often help explain a change while it's being reviewed. Many of them don't belong in the codebase long term.

## Scope

Audit the comments in the files named in the request. If none are named, audit the comments the current branch adds or
changes compared to its base, including uncommitted changes.

## Judge each comment

1. **Does the code below it already say this?** Remove it.
2. **Is it said somewhere else too?** A comment that describes behavior has one home. Keep that one and remove the rest.
3. **Does it make up for a shortcoming in the code?** Look for a different shape or design that wouldn't need explaining,
   and make that change instead.
4. **Is it for the PR reviewer, not a maintainer?** Remove it, and put it in the PR description.

## Exceptions

- Module headers get more leeway on the first question, because they're how someone new finds their way. They're fine
  while they stay abstract.
- Doc comments on an interface can be a bit wordy, because editors show them on hover.

## Report

- **Comments your own branch adds or changes:** fix them. If the third question calls for a change bigger than the
  branch, leave the comment and say so in your report.
- **Comments that already exist, such as a directory's:** list the ones you'd change, with the file, the line and why.
  Wait for sign-off, then make the changes.
