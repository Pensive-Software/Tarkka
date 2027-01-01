use super::*;

fn line(args: &[&str]) -> String {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let line = command_line(Path::new(r"C:\a b\x.exe"), &args);
    String::from_utf16(&line[..line.len() - 1]).unwrap()
}

#[test]
fn arguments_are_quoted_as_they_split_back() {
    assert_eq!(line(&["plain", ""]), r#""C:\a b\x.exe" plain """#);
    assert_eq!(line(&["a b", r"c\"]), r#""C:\a b\x.exe" "a b" c\"#);
    assert_eq!(line(&[r#"say "hi""#]), r#""C:\a b\x.exe" "say \"hi\"""#);
    assert_eq!(line(&[r"end\ "]), r#""C:\a b\x.exe" "end\ ""#);
    assert_eq!(line(&[r"dir\ x\"]), r#""C:\a b\x.exe" "dir\ x\\""#);
}

#[test]
fn container_names_are_short_and_plain() {
    assert_eq!(container_name("rust-analyzer"), "rust-analyzer");
    assert_eq!(container_name("plugin.java/x"), "plugin.java.x");
    let long = container_name(&"x".repeat(100));
    assert!(long.len() <= 64, "{long}");
}
