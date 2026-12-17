use usehid::agent::AgentResult;
use usehid::AgentHID;

use crate::output::print_result;

pub fn run(file: &str, delay: Option<u64>, human: bool) {
    let content = match std::fs::read_to_string(file) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error reading file '{}': {}", file, e);
            std::process::exit(1);
        }
    };

    let mut hid = AgentHID::new();
    let value: serde_json::Value = match serde_json::from_str(&content) {
        Ok(value) => value,
        Err(_) => {
            print_result(&hid.execute_json(&content), human);
            unreachable!();
        }
    };
    let Some(actions) = value.as_array() else {
        print_result(&hid.execute_json("[]"), human);
        unreachable!();
    };

    let delay_duration = delay.map(std::time::Duration::from_millis);
    if !run_actions(
        actions,
        delay_duration,
        |action| hid.execute_json(&action.to_string()),
        |result| print_result(result, human),
    ) {
        std::process::exit(1);
    }
}

fn run_actions<E, O>(
    actions: &[serde_json::Value],
    delay: Option<std::time::Duration>,
    mut execute: E,
    mut output: O,
) -> bool
where
    E: FnMut(&serde_json::Value) -> AgentResult,
    O: FnMut(&AgentResult),
{
    let total = actions.len();

    for (i, action) in actions.iter().enumerate() {
        let result = execute(action);
        output(&result);

        if !result.success {
            return false;
        }

        if let Some(delay) = delay {
            if i + 1 < total {
                std::thread::sleep(delay);
            }
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::format_human;

    #[test]
    fn stops_on_verification_failure_after_emitting_its_receipt() {
        let actions = serde_json::from_str::<Vec<serde_json::Value>>(
            r#"[
                {"action":"fixture_first"},
                {"action":"fixture_verification_failure"},
                {"action":"fixture_must_not_run"}
            ]"#,
        )
        .unwrap();
        let mut results = vec![
            serde_json::from_str::<AgentResult>(r#"{"success":true,"error":null}"#).unwrap(),
            serde_json::from_str::<AgentResult>(
                r#"{
                    "success":false,
                    "error":"verification_failed",
                    "message":"Window verification failed",
                    "receipt":{
                        "action_id":"batch-action",
                        "state_version":12,
                        "validated":true,
                        "submission":{"status":"submitted"},
                        "verification":{"status":"failed"},
                        "cleanup":{"status":"passed"}
                    }
                }"#,
            )
            .unwrap(),
        ]
        .into_iter();
        let mut executed = Vec::new();
        let mut emitted = Vec::new();

        let completed = run_actions(
            &actions,
            None,
            |action| {
                executed.push(action["action"].as_str().unwrap().to_owned());
                results.next().unwrap()
            },
            |result| emitted.push(format_human(result)),
        );

        assert!(!completed);
        assert_eq!(executed, ["fixture_first", "fixture_verification_failure"]);
        assert_eq!(emitted.len(), 2);
        assert!(emitted[1].contains("Error (verification_failed): Window verification failed"));
        assert!(
            emitted[1].contains("receipt submission=submitted verification=failed cleanup=passed")
        );
    }
}
