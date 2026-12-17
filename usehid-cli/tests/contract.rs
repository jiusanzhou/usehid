use serde::Deserialize;
use std::process::Command;
use usehid::agent::AgentErrorCode;

#[derive(Deserialize)]
struct Contract {
    cases: Vec<ContractCase>,
}

#[derive(Deserialize)]
struct ContractCase {
    name: String,
    input: serde_json::Value,
    success: bool,
    error: Option<AgentErrorCode>,
    #[serde(default)]
    fields: serde_json::Map<String, serde_json::Value>,
}

fn run(arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_usehid"))
        .args(arguments)
        .output()
        .expect("run usehid CLI")
}

#[test]
fn exec_matches_shared_agent_v1_contract() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/agent/v1/contract.json");
    let contract: Contract = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();

    for case in contract.cases {
        let request = match case.input {
            serde_json::Value::String(json) => json,
            value => value.to_string(),
        };
        let output = run(&["exec", &request]);
        assert_eq!(output.status.success(), case.success, "case: {}", case.name);
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["success"], case.success, "case: {}", case.name);
        assert_eq!(
            serde_json::from_value::<Option<AgentErrorCode>>(result["error"].clone()).unwrap(),
            case.error,
            "case: {}",
            case.name
        );
        for (field, expected) in case.fields {
            assert_eq!(result.get(&field), Some(&expected), "case: {}", case.name);
        }
    }
}

#[test]
fn batch_run_uses_the_same_json_validation() {
    let path =
        std::env::temp_dir().join(format!("usehid-contract-{}-batch.json", std::process::id()));
    std::fs::write(&path, r#"[{"action":"failsafe_status","unknown":true}]"#).unwrap();
    let output = run(&["run", path.to_str().unwrap()]);
    let _ = std::fs::remove_file(path);

    assert!(!output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["success"], false);
    assert_eq!(result["error"], "invalid_params");
}
