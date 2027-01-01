//! Stateless building blocks that render from props and the theme.

mod action_menu;
mod activity;
mod after_layout;
mod animate;
mod answer_buttons;
mod apart;
mod avatar;
mod back_button;
mod blame_mark;
mod breadcrumb;
mod button;
mod button_group;
mod button_row;
mod card;
mod checkbox;
mod closed_panes;
mod closing_kbd;
mod command_palette;
mod comment_box;
mod comment_card;
mod comment_row;
mod comment_text;
mod comment_title;
mod commit_card;
mod confirm_button;
mod conflict_panes;
mod conflict_row;
mod context_menu;
mod copy_button;
mod dialog;
mod diff;
mod diff_stat;
mod entry_list;
mod error_text;
mod fade_text;
mod file_icon;
mod file_preview;
mod filter_menu;
mod fix;
mod fold_row;
mod folder_field;
mod form_panel;
#[cfg(feature = "mocks")]
mod gallery;
mod guide_line;
mod hanging;
mod hover;
mod hover_card;
mod icon;
mod icon_button;
mod icon_picker;
mod image_viewer;
mod kbd;
mod key_list;
mod label_pill;
mod list_row;
mod loading_line;
mod markdown_text;
mod menu;
mod merge_form;
mod more_line;
mod nav_list;
mod next_card;
mod notice_list;
mod outcome;
mod panel_message;
mod problem;
mod prose;
mod rail;
mod range_slider;
mod reply_box;
mod resize_handle;
mod review_form;
mod reviews_card;
mod run_button;
mod run_table;
mod scroll_box;
mod scroll_to_change;
mod segmented_control;
mod select;
mod server_items;
mod setting_row;
mod settings_heading;
mod smooth_scroll;
mod spinner;
mod split_button;
mod status_mark;
mod status_ring;
mod step_bar;
mod stepper;
mod tab_bar;
mod tab_strip;
mod tag;
mod terminal_button;
#[cfg(test)]
mod test_support;
mod text_area;
#[cfg(feature = "mocks")]
mod theme_gallery;
mod thread;
mod timeline_row;
mod title_bar;
mod toast;
mod toggle;
mod tone;
mod tooltip;
mod transition;
mod trust_dialog;
mod update_button;
mod warning_dialog;

use std::{rc::Rc, sync::Arc};

use gpui::{
    App, AvailableSpace, ElementId, IntoElement, Pixels, SharedString, StatefulInteractiveElement,
    Window, size,
};

pub use action_menu::ActionMenu;
pub use activity::Activity;
pub use after_layout::{after_layout, draw_again};
pub use animate::{Animate, Animated, each_frame};
pub use answer_buttons::{Answer, AnswerButtons};
pub use apart::DrawnApart;
pub use avatar::{Avatar, Pictures};
pub use back_button::BackButton;
pub use blame_mark::{BlameMark, Changed, Recency};
pub use breadcrumb::Breadcrumb;
pub use button::{Button, ButtonStyle};
pub use button_group::ButtonGroup;
pub use button_row::ButtonRow;
pub use card::Card;
pub use checkbox::{Checkbox, Ticked};
pub use closed_panes::{ClosedConflict, ClosedPanes, ClosedPanesState, CrossingLine, Opening};
pub use closing_kbd::ClosingKbd;
pub use command_palette::{
    CommandPalette, KeyHint, Leading, PaletteChip, PaletteEntry, PaletteSection, TrailingText,
};
pub use comment_box::CommentBox;
pub use comment_card::CommentCard;
pub use comment_row::CommentRow;
pub use comment_text::{Part, Said};
pub use comment_title::CommentTitle;
pub use commit_card::CommitCard;
pub use confirm_button::{ConfirmButton, ConfirmState};
pub use conflict_panes::{AnswerBar, Pane, PaneGap, PaneHeads, PaneRow, ResultBar};
pub use conflict_row::{ConflictEdge, ConflictEnd, CurrentRow, SideLabel, SideName};
pub use context_menu::ContextMenu;
pub use copy_button::CopyButton;
pub use diff::{DiffRow, LineKind, Picked};
pub use diff_stat::DiffStat;
pub use entry_list::EntryList;
pub use fade_text::{FadeText, fade_cut};
pub use file_icon::FileIcon;
pub use file_preview::{FilePreview, Picture, Preview, file_size};
pub use filter_menu::{FilterChoice, FilterMenu};
pub use fix::Fix;
pub use fold_row::FoldRow;
pub use folder_field::FolderField;
#[cfg(feature = "mocks")]
pub use gallery::Gallery;
pub use guide_line::guide_line;
pub use hover_card::HoverCard;
pub use icon::{Icon, IconName};
pub use icon_button::IconButton;
pub use icon_picker::IconPicker;
pub use image_viewer::{ImageViewer, Thumbnail, ViewerKeys};
pub use kbd::Kbd;
pub use key_list::KeyList;
pub use label_pill::{LabelPill, label_color};
pub use list_row::{ListRow, ListRowHighlight, RowPlace};
pub use loading_line::LoadingLine;
pub use markdown_text::{
    CodeLook, Colored, Found, Images, MarkdownText, SuggestedLine, image_name, is_badge,
};
pub use menu::{MENU_CONTEXT, MenuAction, Opened, OpensMenu};
pub use merge_form::{MergeForm, MessagePart};
pub use nav_list::{NavItem, NavList};
pub use next_card::NextCard;
pub use notice_list::{NoticeList, NoticeRow};
pub use outcome::{COPIED_FOR, SENT_FOR};
pub use panel_message::PanelMessage;
pub use problem::{Problem, Way};
pub use rail::{Rail, RailButton, RailItem};
pub use range_slider::RangeSlider;
pub use reply_box::ReplyBox;
pub use resize_handle::ResizeHandle;
pub use review_form::ReviewForm;
pub use reviews_card::{ReviewMark, Reviewer, ReviewsCard};
pub use run_button::{RunAction, RunButton, RunChoice, RunState};
pub use run_table::{Arrival, RowBounds, RunField, RunRow, RunTable};
pub use scroll_box::ScrollBox;
pub use scroll_to_change::ScrollToChange;
pub use segmented_control::SegmentedControl;
pub use select::Select;
pub use server_items::{ClickedAction, ItemGroup, ServerItem, ServerItems};
pub use setting_row::SettingRow;
pub use settings_heading::{CardLabel, CategoryHeading, PageHeading};
pub use smooth_scroll::{Scrollable, SmoothScroll, WHEEL_GLIDE, declare_scroll_settings};
pub use spinner::Spinner;
pub use split_button::SplitButton;
pub use status_mark::StatusMark;
pub use status_ring::{RingFill, StatusRing};
pub use step_bar::{Step, StepBar};
pub use stepper::Stepper;
pub use tab_bar::{DraggedTab, Tab, TabBar};
pub use tab_strip::TabStrip;
pub use tag::Tag;
pub use terminal_button::{TerminalAction, TerminalButton, TerminalChoice};
pub use thread::{Thread, ThreadCard, ThreadFold, ThreadRow};
pub use timeline_row::{TimelineLine, TimelineNode, TimelineRow, on_line};
pub use title_bar::{TitleBar, TitleBarCrumb, TitleBarHead, TitleBarProject};
pub use toast::Toast;
pub use toggle::Toggle;
pub use tone::Tone;
pub use tooltip::{Tooltip, text_tooltip};
pub use trust_dialog::TrustDialog;
pub use update_button::{UpdateButton, UpdateState};
pub use warning_dialog::{DialogComments, DialogFiles, WarningDialog};

/// How a component reports a change: called with the new value. An `Rc`, so a component can
/// share one callback among its children.
pub type Callback<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// A [`Callback`] for an event that carries no value, such as a click.
pub fn callback(handler: impl Fn(&mut Window, &mut App) + 'static) -> Callback<()> {
    Rc::new(move |(), window, cx| handler(window, cx))
}

/// How tall `element` is in a space `width` wide, so what's around it can be placed before it's
/// drawn. Only for while a view draws.
pub fn height_at(
    width: Pixels,
    element: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let space = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
    let mut element = element.into_any_element();
    element.layout_as_root(space, window, cx).height
}

/// How wide `element` is with everything on one line. Only for while a view draws.
pub(crate) fn natural_width(
    element: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let space = size(AvailableSpace::MaxContent, AvailableSpace::MinContent);
    let mut element = element.into_any_element();
    element.layout_as_root(space, window, cx).width
}

/// An id for a part of the element with `id`, such as its kept state or one of its animations.
pub(crate) fn child_id(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), part.into())
}

/// Clicks on a component that takes an `on_click` callback.
trait OnClick: StatefulInteractiveElement {
    /// Calls `handler`, if there is one, on a click, and stops the click there, so a control
    /// inside a clickable row doesn't click the row too.
    fn on_click_callback(self, handler: Option<Callback<()>>) -> Self {
        match handler {
            Some(handler) => self.on_click(move |_, window, cx| {
                cx.stop_propagation();
                handler((), window, cx);
            }),
            None => self,
        }
    }
}

impl<E: StatefulInteractiveElement> OnClick for E {}

/// Every component's mocks.
#[cfg(feature = "mocks")]
pub fn mocks() -> Vec<mock::Mock> {
    [
        theme_gallery::mocks(),
        command_palette::mocks(),
        context_menu::mocks(),
        action_menu::mocks(),
        icon::mocks(),
        entry_list::mocks(),
        file_icon::mocks(),
        file_preview::mocks(),
        avatar::mocks(),
        blame_mark::mocks(),
        back_button::mocks(),
        kbd::mocks(),
        key_list::mocks(),
        step_bar::mocks(),
        tag::mocks(),
        label_pill::mocks(),
        toast::mocks(),
        notice_list::mocks(),
        toggle::mocks(),
        select::mocks(),
        filter_menu::mocks(),
        fix::mocks(),
        icon_picker::mocks(),
        image_viewer::mocks(),
        range_slider::mocks(),
        reply_box::mocks(),
        merge_form::mocks(),
        review_form::mocks(),
        reviews_card::mocks(),
        folder_field::mocks(),
        segmented_control::mocks(),
        stepper::mocks(),
        activity::mocks(),
        run_button::mocks(),
        run_table::mocks(),
        server_items::mocks(),
        terminal_button::mocks(),
        update_button::mocks(),
        scroll_box::mocks(),
        markdown_text::mocks(),
        scroll_to_change::mocks(),
        tab_strip::mocks(),
        tab_bar::mocks(),
        button::mocks(),
        button_group::mocks(),
        split_button::mocks(),
        button_row::mocks(),
        icon_button::mocks(),
        copy_button::mocks(),
        confirm_button::mocks(),
        spinner::mocks(),
        panel_message::mocks(),
        problem::mocks(),
        breadcrumb::mocks(),
        status_ring::mocks(),
        diff_stat::mocks(),
        list_row::mocks(),
        tooltip::mocks(),
        commit_card::mocks(),
        hover_card::mocks(),
        timeline_row::mocks(),
        title_bar::mocks(),
        diff::mocks(),
        fold_row::mocks(),
        conflict_panes::mocks(),
        closed_panes::mocks(),
        conflict_row::mocks(),
        answer_buttons::mocks(),
        fade_text::mocks(),
        rail::mocks(),
        resize_handle::mocks(),
        nav_list::mocks(),
        card::mocks(),
        checkbox::mocks(),
        comment_box::mocks(),
        thread::mocks(),
        comment_card::mocks(),
        comment_row::mocks(),
        more_line::mocks(),
        setting_row::mocks(),
        settings_heading::mocks(),
        next_card::mocks(),
        trust_dialog::mocks(),
        warning_dialog::mocks(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "tests click and scroll at window pixels"
)]
mod tests;
