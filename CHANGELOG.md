# Changelog

What each version changes, for the people who use Tarkka. The Update button shows a version's section before it's installed.

## 0.1.5

**New on pull requests**

- SVG images show too, which most badges are.

**New for files**

- Markdown files open as a page to read, with their images and links. Switch between Text and Page above the file.
- A project opens on its README when you had no tabs open there.
- Your tabs come back when you start Tarkka again or return to a project, and so does a split.
- Local variables, parameters and fields in Rust have their own colors before rust-analyzer is ready, and in files it doesn't read. Tarkka Dark and Tarkka Light draw them as plain text, so look for them in Tarkka Paper or your own theme.
- Plugins can add language servers. Settings has a Plugins page where Languages was, and your choices there carry over.
- The title bar shows what a language server is busy with, such as indexing.

**Changed**

- Language servers run in a sandbox, so code in a pull request you review can't read your keys or change your other files. rust-analyzer downloads its own copy of a project's crates, so its first start in each repository takes longer.
- Commits, pushes, pulls, fetches, merges and stashes say how they went wherever you start them, such as from the command palette.
- Push, Pull and Merge say when there was nothing to do.
- Merging a pull request says "Merged", or "Queued", before the form closes. If you close the form first, a notice says how it went.
- Dropping or popping a branch's last stash says so before its row goes away.
- The button that copies comments as a prompt has an outline and an icon, and keeps its size when it says "Copied".
- When work stops on conflicts in a project you don't have open, a notice says so.
- Settings says what each setting does in one line.

**Fixed**

- Stage all during a merge no longer undoes the merge's update to a submodule.
- A font that isn't installed falls back to Tarkka's own, and a warning names it. Before, Tarkka could pick any font or crash.
- A warning about your theme goes away once the problem does.

## 0.1.4

**New on pull requests**

- Images show in descriptions, reviews and comments, in tables too. Click one to open it large, and go through the others with Left and Right. SVG images still show as a box with their name.
- Right-click a line to comment on it or copy it. Ctrl C, or Cmd C on a Mac, copies the lines you picked, without their `+` and `-`.

**New for files**

- See who last changed each line, and when, in a file or a review. Press Ctrl Alt B, or Cmd Option B on a Mac. Rest the pointer on the column to see the commit, and open it or its pull request from there.
- Right-click code for a menu with Cut, Copy and Paste.
- Right-click a file to delete it, or a folder in the Files panel. Deleting a folder also deletes the new and ignored files in it, and those can't be brought back.
- Open folders that Git ignores in the Files panel.

**New for commits**

- Search every commit of the branch in the Changes panel with Ctrl F, or Cmd F on a Mac.
- Expand lists every commit of the branch, back to the first one.
- Right-click a commit to revert it. The revert is staged for you to look over and commit, and you can undo it until then.

**Changed**

- The review form, the merge form and the list of comments close when you click outside them. What you wrote stays.
- The icons in the menu beside Merge have colors.
- Tooltips have the same font as the rest of Tarkka.
- The notes of an update fade at the edge when there's more to scroll to, and menus and forms now fade at the top too.

**Fixed**

- Clicking a line or a file just as the page changes no longer crashes Tarkka or lands on another one.
- On Mac and Linux, Git hooks find the programs your terminal does, such as `npx`, when you open Tarkka from the Dock or the desktop.
- On a Mac, changes load in repositories that use Git LFS from Homebrew.
- On Mac and Linux, Run finds the same programs, functions and aliases as the terminal.
- Double-clicking an answer to a conflict no longer undoes it, and double-clicking Undo no longer gives the other answer.
- Clicking an ignored file in the Files panel opens it instead of a blank tab.

## 0.1.3

**New on pull requests**

- Merge a pull request from its overview, along with the ones under it in its stack. `M` opens the form, where you pick how to merge and edit the message.
- The overview says whether a pull request can merge and, if not, what's in the way.
- If the branch has a merge queue, merging adds the pull request to it. You can see its place and take it out again, and Tarkka tells you if it's dropped.
- Convert a pull request to a draft, mark it as ready, close it or reopen it.
- A stacked pull request lists its whole stack over its files. `]` and `[` go up and down the stack.
- You can review a pull request that changes no files.

**New for files**

- Right-click a file or folder to show it in File Explorer, Finder or your Linux file manager.

**Changed**

- A pull request's checks and reviewers are beside its text, or under its title in a small window. Everyone asked for a review is listed by name.
- The Review button is now called Submit review and stands out more.
- Merged pull requests have a purple icon, and closed ones a red one.
- The Newest button is gone from a pull request's conversation.
- A file with no changes shows whole beside the Changes panel, instead of folded.
- Staged files and settled conflicts have a plain filled circle, without a check in it.
- The Changes panel refreshes much faster in big repositories.

**Fixed**

- Trying again to save a line comment no longer posts it twice if your review was already sent from somewhere else.
- A reply says that it was sent, or why it wasn't, even after its thread couldn't be resolved.
- The button says "Save" when you edit a comment or reply, not "Add comment" or "Add reply".
- The mouse wheel scrolls the page with the pointer on a pinned title, a comment box or anything else that floats over it.
- The Files panel no longer keeps a new file you discarded.
- The cursor stays in view when you switch a folded file to File or Plain.
- The seconds on a closed terminal's toast count down.

## 0.1.2

**Changed**

- Tarkka also takes updates signed with two new release keys.

## 0.1.1

**New on pull requests**

- Reply to threads, right away or as part of your review. You can change or delete a reply until your review is sent.
- Resolve and reopen threads.
- Tarkka tells you when someone pushes commits while you review, and shows them when you ask.
- People and teams have their profile pictures from GitHub.

**Changed**

- The suggested filters on the pull requests page always show, however few pull requests are open.
- Code in a comment has an outline, as it does in an error.

**Fixed**

- Clicking the file bar or a notice no longer picks or comments on the line of code under it.
- Thin lines no longer show between the colored rows of a diff at some zooms and display scales.
- The page no longer jumps away from a comment you're reading when lines are added above it.

## 0.1.0

The first release.
