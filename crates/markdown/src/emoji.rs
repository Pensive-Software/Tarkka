//! Shows emoji for the names GitHub has for them, such as `:tada:`.

/// `text` with its emoji in place of their names. As on GitHub, a name only counts at the start of
/// the text, after a space or after another, so `std::key::Value` stays as it is.
pub(crate) fn shown(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut rest = text;
    let mut starts = true;
    while let Some(at) = rest.find(':') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        shown.push_str(before);
        starts = match before.chars().next_back() {
            Some(last) => last.is_whitespace(),
            None => starts,
        };
        let named = after.split_once(':').filter(|_| starts);
        let emoji = named.and_then(|(name, after)| Some((emojis::get_by_shortcode(name)?, after)));
        starts = emoji.is_some();
        rest = match emoji {
            Some((emoji, after)) => {
                shown.push_str(emoji.as_str());
                after
            }
            None => {
                shown.push(':');
                after
            }
        };
    }
    shown.push_str(rest);
    shown
}
