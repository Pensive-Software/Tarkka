use super::*;
use crate::fixtures::{
    as_of,
    contract::forge::{Served, fails_with},
};
use crate::{ForgeCli, TokenSource};

crate::forge_contract!(keeps_the_forge_contract, |check| {
    let served = Served {
        remote: "github.com/ferry/ferry".into(),
        open: busy().open,
        full: discussed(),
        queues: [884, 891, 899],
    };
    let forge = FakeForge::default();
    let found = forge.find(std::slice::from_ref(&served.remote)).unwrap();
    forge.add_queue(&found.expect("it's on the host"), served.queues[0]);
    check(&forge, &served);
});

#[test]
fn both_reads_fail_with_the_problem_it_is_given() {
    let forge = FakeForge::default();
    let found = forge.find(&["github.com/ferry/ferry".into()]);
    let repository = found.unwrap().expect("it's on the host");
    for problem in [
        ForgeProblem::NoToken {
            cli: ForgeCli::Installed,
        },
        ForgeProblem::Refused {
            token: TokenSource::Variable("GH_TOKEN"),
        },
        ForgeProblem::Hidden {
            me: "vera".into(),
            token: TokenSource::Cli,
        },
        ForgeProblem::RateLimited {
            until: as_of(),
            me: Some("vera".into()),
        },
        ForgeProblem::Offline,
    ] {
        forge.fail(Some(problem.clone()));
        fails_with(problem, &forge, &repository);
    }
}
