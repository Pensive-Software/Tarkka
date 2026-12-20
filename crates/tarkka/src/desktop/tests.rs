use super::*;

#[test]
fn an_entry_is_named_by_its_main_section() {
    let entry = "[Desktop Action new-window]\nName=New Window\n\n[Desktop Entry]\nName=Files\nName[de]=Dateien\n";
    assert_eq!(entry_name(entry), Some("Files"));
}
