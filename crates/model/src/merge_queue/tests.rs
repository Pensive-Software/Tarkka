use super::*;

#[test]
fn a_drop_that_someone_meant_is_no_failure() {
    for (why, severity) in [
        (DropReason::Closed, Severity::Warning),
        (DropReason::TakenOut("noor".into()), Severity::Warning),
        (DropReason::ChecksFailed, Severity::Error),
        (DropReason::Under, Severity::Error),
    ] {
        assert_eq!(why.severity(), severity, "{why:?}");
    }
}
