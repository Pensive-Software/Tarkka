use super::*;

fn snapshot(rope: &Rope) -> TextSnapshot {
    TextSnapshot::new(
        SourceStamp {
            source: SourceId::default(),
            revision: 0,
        },
        rope,
    )
}

#[test]
fn snapshots_share_storage_but_never_follow_mutations() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<TextSnapshot>();
    let mut rope = Rope::from_str(&"é😀\r\n".repeat(2000));
    let before = snapshot(&rope);
    assert!(before.rope().is_instance(&rope));
    let copy = before.clone();
    rope.remove(0..2);
    rope.insert(0, "changed");
    assert_eq!(before.rope().to_string(), "é😀\r\n".repeat(2000));
    assert_eq!(copy.stamp(), before.stamp());
    assert!(copy.rope().is_instance(before.rope()));
}

#[test]
fn equal_revisions_and_storage_do_not_identify_a_source() {
    let rope = Rope::from_str("same text");
    let first = snapshot(&rope);
    let second = snapshot(&rope);
    assert_eq!(first.stamp().revision, second.stamp().revision);
    assert_ne!(first.stamp(), second.stamp());
    let next = TextSnapshot::new(first.stamp().next(), &rope);
    assert_eq!(first.stamp().source, next.stamp().source);
    assert_ne!(first.stamp(), next.stamp());
}

#[test]
fn conversions_are_exact_and_reject_scalar_and_surrogate_interiors() {
    let rope = Rope::from_str("aé😀\r\n中\n");
    for (byte, utf16) in [
        (0, 0),
        (1, 1),
        (3, 2),
        (7, 4),
        (8, 5),
        (9, 6),
        (12, 7),
        (13, 8),
    ] {
        assert_eq!(byte_to_utf16(&rope, byte), Ok(utf16));
        assert_eq!(utf16_to_byte(&rope, utf16), Ok(byte));
    }
    for byte in [2, 4, 5, 6, 10, 11, 14, usize::MAX] {
        assert_eq!(byte_to_utf16(&rope, byte), Err(InvalidOffset));
        assert_eq!(byte_to_point(&rope, byte), Err(InvalidOffset));
    }
    for utf16 in [3, 9, usize::MAX] {
        assert_eq!(utf16_to_byte(&rope, utf16), Err(InvalidOffset));
    }
    assert_eq!(
        validate_range(&rope, &Range { start: 7, end: 3 }),
        Err(InvalidOffset)
    );
    assert_eq!(validate_range(&rope, &(1..2)), Err(InvalidOffset));
    assert_eq!(validate_range(&rope, &(13..13)), Ok(()));
    assert_eq!(
        byte_to_point(&rope, 8),
        Ok(BytePoint { line: 0, column: 8 })
    );
    assert_eq!(
        byte_to_point(&rope, 9),
        Ok(BytePoint { line: 1, column: 0 })
    );
    assert_eq!(
        byte_to_point(&rope, 13),
        Ok(BytePoint { line: 2, column: 0 })
    );
}

#[test]
fn replacement_reports_bytes_and_lf_points_without_normalizing_crlf() {
    let mut rope = Rope::from_str("é\r\n😀x\nlast");
    let inserted = "中\r\n🙂";
    let edit = TextEdit::replacement(&rope, 4..9, inserted).unwrap();
    assert_eq!(edit.old, 4..9);
    assert_eq!(edit.new, 4..13);
    assert_eq!(
        edit.old_points,
        BytePoint { line: 1, column: 0 }..BytePoint { line: 1, column: 5 }
    );
    assert_eq!(
        edit.new_points,
        BytePoint { line: 1, column: 0 }..BytePoint { line: 2, column: 4 }
    );
    rope.remove(rope.byte_to_char(4)..rope.byte_to_char(9));
    rope.insert(rope.byte_to_char(4), inserted);
    assert_eq!(
        byte_to_point(&rope, edit.new.end).unwrap(),
        edit.new_points.end
    );
    assert_eq!(rope.to_string(), "é\r\n中\r\n🙂\nlast");
    assert_eq!(TextEdit::replacement(&rope, 5..5, ""), Err(InvalidOffset));
}

#[test]
fn offsets_follow_ordered_edits_and_lose_their_place_inside_a_replacement() {
    let mut rope = Rope::from_str("let value = 1;");
    let mut edit = |old: Range<usize>, inserted: &str| {
        let edit = TextEdit::replacement(&rope, old.clone(), inserted).unwrap();
        rope.remove(old.clone());
        rope.insert(old.start, inserted);
        edit
    };
    // Type after `value`, then replace the `1`, which the first edit moved along.
    let typed = edit(9..9, "s");
    let replaced = edit(13..14, "2.0");
    let change = TextChange {
        before: SourceStamp {
            source: SourceId::default(),
            revision: 0,
        },
        after: SourceStamp {
            source: SourceId::default(),
            revision: 1,
        },
        edits: vec![typed, replaced],
    };
    assert_eq!(rope.to_string(), "let values = 2.0;");
    // A hint after `value` follows the typing; one before `let` stays.
    assert_eq!(change.map_point(9, Bias::After), Some(10));
    assert_eq!(change.map_point(9, Bias::Before), Some(9));
    assert_eq!(change.map_point(0, Bias::After), Some(0));
    assert_eq!(change.map_point(14, Bias::After), Some(17));
    // A point inside replaced bytes has no place afterwards; one at either end keeps it.
    let wide = TextChange {
        edits: vec![TextEdit::replacement(&Rope::from_str("abcdef"), 1..5, "X").unwrap()],
        ..change.clone()
    };
    assert_eq!(wide.map_point(3, Bias::After), None);
    assert_eq!(wide.map_point(5, Bias::After), Some(2));
    assert_eq!(wide.map_point(1, Bias::Before), Some(1));
    // A range grows over the replacement it overlapped.
    assert_eq!(change.map_range(&(4..14)), 4..17);
    assert_eq!(wide.map_range(&(2..6)), 1..3);
}

#[test]
fn empty_text_and_line_end_edits_have_valid_points() {
    let rope = Rope::new();
    assert_eq!(byte_to_utf16(&rope, 0), Ok(0));
    assert_eq!(utf16_to_byte(&rope, 0), Ok(0));
    let edit = TextEdit::replacement(&rope, 0..0, "\r\n").unwrap();
    assert_eq!(edit.new, 0..2);
    assert_eq!(edit.new_points.end, BytePoint { line: 1, column: 0 });
}
