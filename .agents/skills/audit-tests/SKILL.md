---
name: audit-tests
description: Find tests that can't catch a real bug, either because they can pass while the code is broken or because they only fail when someone changes behavior on purpose. Use on the tests a change adds, or on any directory's tests when asked.
disable-model-invocation: true
---

# audit-tests

A test is worth keeping when a pass proves what its name claims and a failure means something broke. Most cases come
down to one question: could someone break this by accident, without anything else noticing?

## Scope

Audit the tests named in the request. If none are named, audit the tests the current branch adds or changes compared
to its base. Skip tests that were only updated for a renamed or moved API.

## Judge each test

1. **Can it pass while the thing it claims is broken?** Drop it, or narrow its name until a pass proves the claim.
   - It never fails: no assertions, a swallowed exception, or an assertion on a value the test itself set up.
   - It mostly tests mocks: the code that matters is replaced, so it checks the stand-in.
   - It runs a copy of production logic instead of the real code.
   - It checks code against outside data typed into the test, such as an API response, a file format or another
     service's schema. When the real source changes, the test stays green.
   - It claims to check a contract between two components, but only one of them is real.
   - A step it takes, or a result its name claims, has no assertion behind it. Remove the step, or rename the test to
     what its assertions prove.
2. **Does it only fail when someone changes behavior on purpose?** Drop it. Whoever makes the change updates the test
   in the same commit, so it catches nothing.
   - Exact output text, formats, constants, layout numbers, colors or ordering that is a product choice.
   - A function a few lines long whose only behavior is the product choice it encodes. Anyone editing it reads it
     whole.
   - Snapshots that get regenerated whenever they fail.
   - Asserting which internal calls happen, in what order, instead of what the code produces.
3. **Does it only guard against input our own code produces?** Drop it: a data file we generate, or ids our own
   builder writes. Keep it when that input crosses versions: data an older build saved, or a newer file an older
   client reads.
4. **Does another kept test already fail for the same bug?** Drop the weaker one.
5. **Did it only exist to check a move, port or rewrite?** Drop it once that work has landed.

Running real code is not by itself a reason to keep a test. Keep tests that a refactor or an unrelated change could
break: contracts between parts that change separately (saved data and its reader, another service, older clients),
paths of one state machine that an edit to another path can reach, public behavior end to end, concurrency and
lifecycle, persistence and recovery, error handling, boundaries (empty, null, zero, maximum, rounding) on input the
code can actually receive, and time zones and dates.

When a test runs real code on assumed inputs, such as events in the order an outside system sends them today, keep it
and say so in its name or description. Then the reader knows what a pass proves.

## Report

- **Tests your own branch adds or changes, before its PR:** apply the verdicts, then report one line on what kinds of
  tests went or were renamed, and why.
- **Tests that already exist, such as a directory's:** show one table: the test, keep, drop or rename, and one line of
  reasoning. Wait for sign-off, then apply the verdicts.

## Applying the verdicts

Rename the tests marked rename. Delete the tests marked drop, then remove what only they needed: visibility widened for a
test, exports, test-only methods or flags, code split out so a test could reach it, fixtures, and docs that mention the
removed tests. Keep shared helpers while a kept test still uses them. Run the remaining tests.
