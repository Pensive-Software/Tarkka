use super::Popover;

impl<K> Popover<K> {
    /// Looks as if the pointer were on the row at `highlighted`.
    pub fn highlight(&mut self, highlighted: Option<usize>) {
        if let Some(open) = &mut self.open {
            open.highlighted = highlighted;
        }
    }
}
