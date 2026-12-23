use super::Popover;

impl<K> Popover<K> {
    /// Fills the row at `highlighted` as if the pointer were on it, for a mock.
    pub fn highlight(&mut self, highlighted: Option<usize>) {
        if let Some(open) = &mut self.open {
            open.highlighted = highlighted;
        }
    }
}
