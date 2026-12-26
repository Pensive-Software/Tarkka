//! The main view's one half, or its two once it's split, and which of them was used last.

use std::{
    cell::Cell,
    iter, mem,
    ops::{Index, IndexMut},
    rc::Rc,
};

use gpui::{Bounds, Entity, Pixels};
use model::FileKey;

use super::{
    half::Half,
    split::Side,
    tabs::{FileTab, Tab, TabId},
};
use crate::editor::Editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Which {
    /// The left or top one, or the only one.
    First,
    /// The right or bottom one. Once the halves joined, it's the only one too.
    Second,
}

pub(super) struct Halves {
    first: Half,
    split: Option<Split>,
}

pub(super) struct Split {
    second: Half,
    used: Which,
    /// Whether the halves are one above the other, rather than side by side.
    pub down: bool,
    /// How much of the main view the first half takes.
    pub share: f32,
    /// Where the halves were last drawn, to turn a drag of the edge into a share.
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Index<Which> for Halves {
    type Output = Half;

    fn index(&self, which: Which) -> &Half {
        match (which, &self.split) {
            (Which::Second, Some(split)) => &split.second,
            _ => &self.first,
        }
    }
}

impl IndexMut<Which> for Halves {
    fn index_mut(&mut self, which: Which) -> &mut Half {
        match (which, &mut self.split) {
            (Which::Second, Some(split)) => &mut split.second,
            _ => &mut self.first,
        }
    }
}

impl Halves {
    pub fn new(half: Half) -> Self {
        Self {
            first: half,
            split: None,
        }
    }

    pub fn split(&self) -> Option<&Split> {
        self.split.as_ref()
    }

    pub fn split_mut(&mut self) -> Option<&mut Split> {
        self.split.as_mut()
    }

    /// The half used last.
    pub fn which_used(&self) -> Which {
        self.split.as_ref().map_or(Which::First, |split| split.used)
    }

    /// `None` until the view is split.
    pub fn which_other(&self) -> Option<Which> {
        self.split.as_ref().map(|split| match split.used {
            Which::First => Which::Second,
            Which::Second => Which::First,
        })
    }

    pub fn used(&self) -> &Half {
        &self[self.which_used()]
    }

    pub fn used_mut(&mut self) -> &mut Half {
        let used = self.which_used();
        &mut self[used]
    }

    /// The half used last comes last, so what it reports is what stands.
    pub fn each(&self) -> impl Iterator<Item = Which> + use<> {
        self.which_other()
            .into_iter()
            .chain(iter::once(self.which_used()))
    }

    /// The half with the tab, or the one used last when both or neither have it.
    pub fn which_has(&self, id: &TabId) -> Which {
        let has = |which: &Which| self[*which].tabs.position(id).is_some();
        let used = self.which_used();
        let other = self.which_other().filter(|_| !has(&used));
        other.filter(has).unwrap_or(used)
    }

    pub fn file_mut(&mut self, key: &FileKey) -> Option<&mut FileTab> {
        let which = self.which_has(&TabId::File(key.clone()));
        self[which].tabs.file_mut(key)
    }

    /// The tabs of the half used last come first.
    pub fn tabs(&self) -> impl Iterator<Item = &Tab> {
        let other = self.which_other().into_iter();
        iter::once(self.which_used())
            .chain(other)
            .flat_map(|which| self[which].tabs.iter())
    }

    pub fn use_half(&mut self, which: Which) {
        if let Some(split) = &mut self.split {
            split.used = which;
        }
    }

    /// Returns the half [with the tab](Self::which_has), which is the one used last from now on.
    pub fn use_half_with(&mut self, id: &TabId) -> Which {
        let which = self.which_has(id);
        self.use_half(which);
        which
    }

    pub fn use_half_of(&mut self, editor: &Entity<Editor>) {
        if let Some(which) = self.each().find(|&which| self[which].editor == *editor) {
            self.use_half(which);
        }
    }

    /// Puts `half` on the `side` of the one there is, which stays the one used last.
    pub fn split_with(&mut self, half: Half, side: Side) {
        let (second, used) = match side {
            Side::Left | Side::Top => (mem::replace(&mut self.first, half), Which::Second),
            Side::Right | Side::Bottom => (half, Which::First),
        };
        self.split = Some(Split {
            second,
            used,
            down: matches!(side, Side::Top | Side::Bottom),
            share: 0.5,
            bounds: Rc::default(),
        });
    }

    /// Leaves the half used last, with the other's tabs at the end of its row. Returns whether there
    /// were two.
    pub fn join(&mut self) -> bool {
        let Some(split) = self.split.take() else {
            return false;
        };
        let other = match split.used {
            Which::First => split.second,
            Which::Second => mem::replace(&mut self.first, split.second),
        };
        self.first.tabs.append(other.tabs);
        true
    }
}
