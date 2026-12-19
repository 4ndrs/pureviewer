use std::process::Command;

#[test]
fn no_arguments_prints_usage_and_exits() {
    let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"Usage: pureviewer <image-or-directory>\n");
}
