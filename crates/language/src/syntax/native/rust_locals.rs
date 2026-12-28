//! Which names in Rust code are local variables and parameters, worked out from the scopes that
//! declare them, since a query can't tell a local from a function, a module or a static.

use std::ops::Range;

use text::Rope;
use tree_sitter::Node;

use super::node_text;
use crate::{TokenRole, syntax::SyntaxCancellation};

/// Work still to do, on a stack rather than by recursion, since source can nest without limit.
enum Step<'tree> {
    /// Color the names that `Node` uses.
    Read(Node<'tree>),
    /// Declare the names a pattern binds.
    Bind(Node<'tree>, TokenRole),
    /// Forget what was declared since the scope began.
    Leave(Scope),
}

/// The names in scope, as a range of `Finder::declared`. A function can't see the locals around
/// it, so its scope starts after them.
#[derive(Clone, Copy)]
struct Scope {
    start: usize,
    end: usize,
}

struct Finder<'a> {
    rope: &'a Rope,
    visible: &'a [Range<usize>],
    declared: Vec<(Vec<u8>, TokenRole)>,
    /// Where the current function's names start in `declared`.
    function: usize,
    found: Vec<(Range<usize>, TokenRole)>,
}

/// Each name in the `visible` ranges that's a local or a parameter, or `None` when cancelled.
pub(super) fn find(
    root: Node<'_>,
    rope: &Rope,
    visible: &[Range<usize>],
    cancel: &SyntaxCancellation,
) -> Option<Vec<(Range<usize>, TokenRole)>> {
    let mut finder = Finder {
        rope,
        visible,
        declared: Vec::new(),
        function: 0,
        found: Vec::new(),
    };
    let mut steps = vec![Step::Read(root)];
    while let Some(step) = steps.pop() {
        if cancel.is_cancelled() {
            return None;
        }
        let mut next = match step {
            Step::Read(node) => finder.read(node),
            Step::Bind(node, role) => finder.bind(node, role),
            Step::Leave(scope) => {
                finder.function = scope.start;
                finder.declared.truncate(scope.end);
                continue;
            }
        };
        next.reverse();
        steps.append(&mut next);
    }
    Some(finder.found)
}

impl Finder<'_> {
    /// Returns what's left to do for `node`, in the order names come into scope.
    fn read<'tree>(&mut self, node: Node<'tree>) -> Vec<Step<'tree>> {
        let read = |field| node.child_by_field_name(field).map(Step::Read);
        let bind = |field, role| {
            node.child_by_field_name(field)
                .map(|node| Step::Bind(node, role))
        };
        let leave = Some(Step::Leave(Scope {
            start: self.function,
            end: self.declared.len(),
        }));
        let variable = TokenRole::Variable;
        let steps = match node.kind() {
            // These declare names for the code after them, so they count even when out of view.
            "let_declaration" => vec![
                read("value"),
                read("alternative"),
                bind("pattern", variable),
            ],
            "let_condition" => vec![read("value"), bind("pattern", variable)],
            "let_chain" => return children(node).map(Step::Read).collect(),

            _ if !self.is_visible(node) => return Vec::new(),
            "identifier" => {
                let name = self.name(node);
                let declared = self.declared[self.function..].iter().rev();
                if let Some(&(_, role)) = declared.into_iter().find(|(known, _)| *known == name) {
                    self.found.push((node.byte_range(), role));
                }
                return Vec::new();
            }
            "function_item" => {
                self.function = self.declared.len();
                vec![
                    bind("parameters", TokenRole::Parameter),
                    read("body"),
                    leave,
                ]
            }
            "closure_expression" => vec![
                bind("parameters", TokenRole::Parameter),
                read("body"),
                leave,
            ],
            "block" => children(node)
                .map(|child| Some(Step::Read(child)))
                .chain([leave])
                .collect(),
            "if_expression" => vec![
                read("condition"),
                read("consequence"),
                leave,
                read("alternative"),
            ],
            "while_expression" => vec![read("condition"), read("body"), leave],
            "for_expression" => {
                vec![
                    read("value"),
                    bind("pattern", variable),
                    read("body"),
                    leave,
                ]
            }
            "match_arm" => {
                let guard = node
                    .child_by_field_name("pattern")
                    .and_then(|pattern| pattern.child_by_field_name("condition"));
                vec![
                    bind("pattern", variable),
                    guard.map(Step::Read),
                    read("value"),
                    leave,
                ]
            }
            "macro_invocation" => return children(node).skip(1).map(Step::Read).collect(),
            "token_tree" => return macro_names(node).map(Step::Read).collect(),
            // The names in these are never locals. A shorthand field is colored as the field.
            "attribute_item"
            | "inner_attribute_item"
            | "label"
            | "lifetime"
            | "macro_definition"
            | "scoped_identifier"
            | "scoped_type_identifier"
            | "shorthand_field_initializer"
            | "use_declaration" => return Vec::new(),
            _ => return children(node).map(Step::Read).collect(),
        };
        steps.into_iter().flatten().collect()
    }

    fn bind<'tree>(&mut self, node: Node<'tree>, role: TokenRole) -> Vec<Step<'tree>> {
        let field = |name| node.child_by_field_name(name);
        let bind = |node| Step::Bind(node, role);
        match node.kind() {
            "identifier" => {
                let name = self.name(node);
                // In capitals it's a constant or a variant to match, not a new name.
                let first = name.iter().find(|&&byte| byte != b'_');
                if !first.is_some_and(u8::is_ascii_uppercase) {
                    self.declared.push((name, role));
                    if self.is_visible(node) {
                        self.found.push((node.byte_range(), role));
                    }
                }
                Vec::new()
            }
            "shorthand_field_identifier" => {
                self.declared.push((self.name(node), role));
                Vec::new()
            }
            "parameter" => field("pattern").map(bind).into_iter().collect(),
            "field_pattern" => field("pattern")
                .or(field("name"))
                .map(bind)
                .into_iter()
                .collect(),
            "box_pattern"
            | "captured_pattern"
            | "closure_parameters"
            | "match_pattern"
            | "mut_pattern"
            | "or_pattern"
            | "parameters"
            | "ref_pattern"
            | "reference_pattern"
            | "slice_pattern"
            | "struct_pattern"
            | "tuple_pattern"
            | "tuple_struct_pattern" => {
                let other = [field("type"), field("condition")];
                children(node)
                    .filter(|child| !other.contains(&Some(*child)))
                    .map(bind)
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn name(&self, node: Node<'_>) -> Vec<u8> {
        node_text(self.rope, node).flatten().copied().collect()
    }

    fn is_visible(&self, node: Node<'_>) -> bool {
        let bytes = node.byte_range();
        self.visible
            .iter()
            .any(|range| range.start < bytes.end && bytes.start < range.end)
    }
}

fn children(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut cursor = node.walk();
    let children: Vec<_> = node.named_children(&mut cursor).collect();
    children.into_iter()
}

/// The names in a macro's tokens that could be locals, and the groups of tokens in it. A macro's
/// input isn't parsed, so the tokens beside a name are all that tell it from a field, a method or
/// a path.
fn macro_names(tokens: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut cursor = tokens.walk();
    let all: Vec<_> = tokens.children(&mut cursor).collect();
    let kind = |index: Option<usize>| {
        index
            .and_then(|index| all.get(index))
            .map_or("", |node: &Node<'_>| node.kind())
    };
    let names: Vec<_> = (0..all.len())
        .filter(|&index| match all[index].kind() {
            "token_tree" => true,
            "identifier" => {
                !matches!(kind(index.checked_sub(1)), "." | "::")
                    && !matches!(kind(Some(index + 1)), "::" | ":" | "!")
            }
            _ => false,
        })
        .map(|index| all[index])
        .collect();
    names.into_iter()
}
