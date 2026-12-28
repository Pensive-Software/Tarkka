use super::*;

fn tokens(set: &'static [(&str, &str)]) -> Tokens {
    let variable = move |name: &str| {
        let mut set = set.iter();
        set.find(|(other, _)| *other == name)
            .map(|(_, value)| value.to_string())
    };
    Tokens::new(variable, Cli::new(Programs::default()))
}

#[test]
fn gh_token_wins_and_an_empty_one_counts_as_unset() {
    let both = tokens(&[("GITHUB_TOKEN", "second"), ("GH_TOKEN", "first\n")]);
    let token = both.token().unwrap();
    assert_eq!(token.value, "first");
    assert_eq!(token.source, TokenSource::Variable("GH_TOKEN"));

    let empty = tokens(&[("GITHUB_TOKEN", "second"), ("GH_TOKEN", "")]);
    let token = empty.token().unwrap();
    assert_eq!(token.value, "second");
    assert_eq!(token.source, TokenSource::Variable("GITHUB_TOKEN"));
}
