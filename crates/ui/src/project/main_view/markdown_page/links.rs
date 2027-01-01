//! Where a link in a Markdown file goes, by the address it's written with.

use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
};

use markdown::Block;
use percent_encoding::percent_decode_str;
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory as _};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A web page or a mail address.
    Page,
    /// A heading in the same file, by the name its link gives it.
    Heading(String),
    /// The path from the worktree's root, which starts with `..` when it's outside.
    File(PathBuf),
}

/// Where `address` goes from the file at `from`. One that starts with `/` is from the worktree's
/// root, as on GitHub.
pub(super) fn target(from: &Path, address: &str) -> Target {
    let decoded = |text: &str| percent_decode_str(text).decode_utf8_lossy().into_owned();
    let (path, heading) = address.split_once('#').unwrap_or((address, ""));
    let path = path.split('?').next().unwrap_or_default();
    if path
        .split('/')
        .next()
        .is_some_and(|first| first.contains(':'))
    {
        return Target::Page;
    }
    if path.is_empty() {
        return Target::Heading(decoded(heading));
    }
    let path = decoded(path);
    let folder = match path.starts_with('/') {
        true => Path::new(""),
        false => from.parent().unwrap_or(Path::new("")),
    };
    let mut file = folder.to_path_buf();
    for part in Path::new(path.trim_start_matches('/')).components() {
        match part {
            Component::Normal(part) => file.push(part),
            Component::CurDir => {}
            Component::ParentDir if file.file_name().is_some() => {
                file.pop();
            }
            _ => file.push(".."),
        }
    }
    Target::File(file)
}

/// The place in `blocks` of the heading that a link calls `name`, as GitHub names them: in lower
/// case, with dashes for spaces and without emoji or most punctuation. Ones named the same are counted.
pub(super) fn heading(blocks: &[Block], name: &str) -> Option<usize> {
    let mut seen = HashMap::<String, usize>::new();
    blocks.iter().position(|block| {
        let Block::Heading(_, text) = block else {
            return false;
        };
        let text = text.text.to_lowercase();
        let kept = text.chars().filter_map(|c| match c {
            ' ' => Some('-'),
            c => (c.is_alphanumeric() || is_mark(c) || matches!(c, '-' | '_')).then_some(c),
        });
        let plain: String = kept.collect();
        let count = seen.entry(plain.clone()).or_default();
        *count += 1;
        match *count {
            1 => plain == name,
            count => format!("{plain}-{}", count - 1) == name,
        }
    })
}

/// Whether it changes the character before it, such as a vowel sign, or the one that has an emoji in
/// color.
fn is_mark(c: char) -> bool {
    c.general_category_group() == GeneralCategoryGroup::Mark
}

#[cfg(test)]
mod tests;
