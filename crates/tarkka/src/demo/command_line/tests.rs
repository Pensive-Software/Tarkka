use super::*;

fn args(text: &str) -> Result<Options, String> {
    parse(text.split_whitespace().map(String::from))
}

#[test]
fn reads_a_mock_and_a_size() {
    let expected = Options {
        mock: Some("project/unsaved".into()),
        size: Some(size(px(1280.), px(800.))),
    };
    assert_eq!(args("--mock project/unsaved --size 1280x800"), Ok(expected));
    assert_eq!(args(""), Ok(Options::default()));
}

#[test]
fn says_what_is_wrong_with_the_options() {
    assert!(
        args("--size 1280")
            .unwrap_err()
            .starts_with("`1280` isn't a size")
    );
    assert!(
        args("--mock")
            .unwrap_err()
            .starts_with("--mock needs a value")
    );
    assert!(
        args("--theme light")
            .unwrap_err()
            .starts_with("unknown option")
    );
}
