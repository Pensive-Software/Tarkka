use std::time::Instant;

use super::*;

#[test]
fn another_program_that_holds_the_output_isnt_waited_for() {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 30 & cat"]);
    let started = Instant::now();
    let output = output_of(command, b"file", Duration::from_millis(200));
    assert_eq!(output, None);
    assert!(started.elapsed() < Duration::from_secs(20));
}
