//! The line down the side of rows that belong together, such as those in one folder.

use gpui::{Div, Hsla, Styled, div};
use theme::{Dp, HAIRLINE};

/// Starts `left` from the edge of what it's a child of, which has to be `relative`, and is as tall.
pub fn guide_line(left: Dp, color: Hsla) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(left)
        .w(HAIRLINE)
        .bg(color)
}
