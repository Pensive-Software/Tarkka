---
name: design
description: Start a design session whose drafts use the theme crate's tokens.
disable-model-invocation: true
---

# Design

Sets up a design session whose boards use the app's own values. Boards are screens and components of the Tarkka app, not web pages, drawn as HTML and shown inline in the chat. Drafts are throwaway. Once a design is built, its mocks are the record.

## Setup

1. Read `docs/design.md` for the feel every draft aims for.
2. Read the `theme` crate. It is the only source of colors, fonts and sizes.
3. The session's topic comes with the invocation ($ARGUMENTS in Claude Code). If there is none, ask for one before making anything.
4. Look at how the app does it today, in its code and with `cargo mocks <filter>`. Say so if it already does part of what's asked, and draw what's new in the real screen.
5. Write `target/design/<topic>/tokens.css` from the crate. Git ignores `target/`.
   - `--<field>` for each color role
   - `--font_<field>` for each font
   - a `[data-density="<preset in lower case>"]` block per density preset, with `--<field>` for its sizes and `--<role>_size`, `--<role>_line_height` and `--<role>_weight` for each text role. The default preset's block also matches `:root`.
   - a `.typeset-<role>` class per text role that sets size, line height and weight from those variables

## Drafting

What to draw, how many boards and how to lay them out is up to you. These are the things you can't tell from the code:

- **Where it's seen.** Boards show inline in a chat, 728px wide, and narrower in a side pane or on a phone. A whole window has to be cropped or scaled to fit there, so write the scale on it.
- **Which values.** Use the ones in `tokens.css`. Go beyond them when the design needs it, and mark it on the board, so the user knows they'd be approving something new.
- **What can be built.** GPUI draws solid and linear-gradient fills, borders, box shadows, flex and grid. It animates opacity, position, size and color, and only SVGs can scale or rotate. Check its source at the version in `Cargo.lock` before you rule anything else in or out, and mark what would take hand-built work.
- **How choices get made.** The user picks by looking, one thing at a time, and a page of options at once is too much. `questions.html`, next to this file, asks that way and ends in text they copy into the chat. It shows small drawings side by side, or one at full size that the options switch. Ask what changes how it looks or works, and settle the rest yourself.

## Showing a board

1. Put the page in one file, with `tokens.css` inlined and the theme's fonts from Google Fonts. Both tools take only that.
2. Check it with `html_preview`. Read the PNG and the console, and fix overlaps, clipping and wrapping before the user sees it. It can't click, so preview every state the user can get to.
3. Show it with `html_render`, at the `contentHeight` the preview returned, with no background of its own.
4. Keep the message short. The user looks at the board and may skip the text, so what they have to decide belongs on the board.
5. What they write next to their picks counts as much as the picks. If it questions the layout itself, draw that anew instead of asking the next detail.

Without these tools, render each board to a PNG with a headless browser and give the paths.

## Building an approved draft

Follow `docs/architecture.md` for where the code goes. Render it with `cargo mocks <filter>` and compare the PNGs to the board at the same size until they match.

1. **Build the parts first.** Anything the boards draw in more than one place, such as a keycap or a toggle, becomes its own component with a gallery. Render and match those before building the component that uses them.
2. **Port the boards' data as mocks.** Give each board state a mock with the same name and the same sample data, so every PNG has exactly one board to compare against. Add one Dense mock per screen, and another only where Dense lays out differently or has broken before. A mock is one frame, so give an animated board's resting states their own mocks.
3. **Derive new sizes from the theme.** Write a size the crate lacks in terms of a density field, like `row_height * 2 - 8px`, so Dense follows without a second value. Props that pick a color take a role, never a hex value.
4. **Add icons through `assets`.** Download the Lucide SVG at the version the other icons use into `assets/icons`, list it in the `assets` crate, and add its `IconName`. A test fails if a name has no file.
5. **Compare, then fix.** Open each PNG next to the board's preview. Mocks render at twice their size. For text of two sizes on one line, give both the same line height and center them, because `items_baseline` doesn't line them up in GPUI.
6. **Pixel-peep every component you made.** Once the view matches, go back over the gallery of each component you added or changed, one PNG at a time, at full size beside its board. Check edges and alignment to the pixel, each gap against the board's value, text size, weight and color, and every state the gallery shows, then the same in Dense. Fix what differs and render again until nothing does. A component that looks right inside the view can still be a pixel off on its own.
7. **Hand over for review.** Run the checks in `AGENTS.md`, then run `cargo mocks <subject>/` and show the subject's atlas, `target/mocks/<subject>.png` and any `-2`, `-3` pages after it, not a description of it. A subject with one mock has no atlas, so show that mock's PNG. Don't commit. The user reviews the diff.
