use serde::Deserialize;
use usehid::agent::AgentErrorCode;
use usehid::AgentHID;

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

fn contract() -> Contract {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/agent/v1/contract.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn request_json(input: &serde_json::Value) -> String {
    match input {
        serde_json::Value::String(json) => json.clone(),
        value => value.to_string(),
    }
}

#[test]
fn shared_agent_v1_contract() {
    let contract = contract();
    assert!(!contract.cases.is_empty());

    for case in contract.cases {
        let result = AgentHID::new().execute_json(&request_json(&case.input));
        assert_eq!(result.success, case.success, "case: {}", case.name);
        assert_eq!(result.error, case.error, "case: {}", case.name);
        let json = serde_json::to_value(&result).unwrap();
        if case.success {
            assert!(result.message.is_none(), "case: {}", case.name);
            assert!(json["error"].is_null(), "case: {}", case.name);
        } else {
            assert!(
                result
                    .message
                    .as_deref()
                    .is_some_and(|message| !message.is_empty()),
                "case: {}",
                case.name
            );
        }
        for (field, expected) in case.fields {
            assert_eq!(json.get(&field), Some(&expected), "case: {}", case.name);
        }
    }
}

#[test]
fn canonical_and_legacy_names_have_identical_validation() {
    for (canonical, legacy) in [
        (
            r#"{"action":"click","button":"invalid"}"#,
            r#"{"action":"mouse_click","button":"invalid"}"#,
        ),
        (
            r#"{"action":"move","x":1,"y":2,"tween":"invalid"}"#,
            r#"{"action":"mouse_move","x":1,"y":2,"tween":"invalid"}"#,
        ),
        (
            r#"{"action":"drag","x":1,"y":2,"button":"invalid"}"#,
            r#"{"action":"mouse_drag","x":1,"y":2,"button":"invalid"}"#,
        ),
    ] {
        let canonical = AgentHID::new().execute_json(canonical);
        let legacy = AgentHID::new().execute_json(legacy);
        assert_eq!(canonical.error, legacy.error);
        assert_eq!(canonical.message, legacy.message);
    }
}
