use super::*;
use text::{Rope, SourceId, SourceStamp, TextEdit};

#[test]
fn incrementally_reparses_a_method_body_and_shifts_later_roles() {
    let original = "class Example { void main() { this.old(); } void more() { more(); } }";
    let start = original.find("this.old").unwrap();
    let stamp = SourceStamp {
        source: SourceId::default(),
        revision: 0,
    };
    let mut rope = Rope::from_str(original);
    let input = TextSnapshot::new(stamp.clone(), &rope);
    let cancel = SyntaxCancellation::default();
    let mut java = Java::default();
    assert!(java.parse(&input, None, &cancel));

    let replacement = "Example.call";
    let range = start..start + "this.old".len();
    let edit = TextEdit::replacement(&rope, range.clone(), replacement).unwrap();
    rope.remove(range.clone());
    rope.insert(start, replacement);
    let change = TextChange {
        before: stamp.clone(),
        after: stamp.next(),
        edits: vec![edit],
    };
    let input = TextSnapshot::new(change.after.clone(), &rope);
    let mut cold = Java::default();
    assert!(cold.parse(&input, None, &cancel));
    let old = java.parsed.as_ref().unwrap();
    let new = cold.parsed.as_ref().unwrap();
    let updated = reparse_body(old, &new.source, &new.tokens, &range, &cancel).unwrap();
    assert_eq!(updated.roles, new.index.roles);
    assert_eq!(updated.bodies, new.index.bodies);
    assert!(java.parse(&input, Some(&[change]), &cancel));
    let range = 0..rope.len_bytes();
    assert_eq!(
        java.tokens(&input, std::slice::from_ref(&range), &cancel),
        cold.tokens(&input, &[range], &cancel)
    );

    let body = &new.index.bodies[0];
    assert!(
        reparse_body(
            new,
            &new.source,
            &new.tokens,
            &(body.start..body.start),
            &cancel
        )
        .is_none()
    );
}
