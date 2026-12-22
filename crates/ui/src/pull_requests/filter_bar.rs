//! The bar over the list: a field to search in.

use gpui::{Context, Div, Window, div, prelude::*};
use theme::dp;

use super::page::Page;
use crate::search_field::search_field;

impl Page {
    pub(super) fn filter_bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let search = search_field(&self.search, None, window, cx).w(dp(220.));
        div().flex().flex_none().py_4().child(search)
    }
}
