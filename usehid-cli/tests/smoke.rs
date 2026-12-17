use serde_json::Value;
use std::process::Command;

fn run(arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_usehid"))
        .args(arguments)
        .output()
        .expect("run usehid CLI")
}

#[test]
fn help_does_not_require_a_device() {
    let output = run(&["--help"]);
    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .contains("virtual HID device"));
}

#[test]
fn failsafe_status_returns_json_without_a_device() {
    let output = run(&["exec", r#"{"action":"failsafe_status"}"#]);
    assert!(output.status.success());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["success"], true);
    assert!(result.get("enabled").is_some());
    assert!(result.get("triggered").is_some());
}

#[test]
fn validate_human_output_does_not_execute_the_nested_click() {
    let output = run(&[
        "--human",
        "exec",
        r#"{"action":"validate","request":{"action":"click","x":10,"y":20}}"#,
    ]);
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "valid=true\n");
}

#[test]
fn invalid_json_returns_json_and_a_nonzero_exit_code() {
    let output = run(&["exec", "{"]);
    assert!(!output.status.success());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["success"], false);
}
