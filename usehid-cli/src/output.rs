use std::fmt::Write as _;
use usehid::agent::AgentResult;

pub fn print_result(result: &AgentResult, human: bool) {
    if human {
        let output = format_human(result);
        if result.success {
            print!("{output}");
        } else {
            eprint!("{output}");
        }
    } else {
        print_json(result);
    }

    if !result.success {
        std::process::exit(1);
    }
}

fn print_json(result: &AgentResult) {
    println!("{}", format_json(result));
}

fn format_json(result: &AgentResult) -> String {
    serde_json::to_string(result).unwrap()
}

pub(crate) fn format_human(result: &AgentResult) -> String {
    let mut output = String::new();

    if !result.success {
        if let Some(error) = result.error {
            writeln!(
                output,
                "Error ({}): {}",
                error.as_str(),
                result.message.as_deref().unwrap_or("Agent action failed")
            )
            .unwrap();
        }
    }

    if result.capabilities.is_some() {
        append_capabilities(&mut output, result);
        return output;
    }

    if result.preflight.is_some() {
        append_preflight(&mut output, result);
    }

    if result.snapshot.is_some() {
        append_snapshot(&mut output, result);
        return output;
    }

    if result.receipt.is_some() {
        append_receipt(&mut output, result);
        return output;
    }

    if result.preflight.is_some() {
        return output;
    }

    if result.cancel.is_some() {
        append_cancel(&mut output, result);
        return output;
    }

    if !result.success {
        return output;
    }

    if let Some(displays) = &result.displays {
        if displays.is_empty() {
            writeln!(output, "No active displays").unwrap();
        }
        for display in displays {
            let bounds = display.bounds;
            writeln!(
                output,
                "{} primary={} bounds={},{} {}x{}",
                display.id, display.primary, bounds.x, bounds.y, bounds.width, bounds.height
            )
            .unwrap();
        }
        return output;
    }

    if let Some(valid) = result.valid {
        writeln!(output, "valid={valid}").unwrap();
        return output;
    }

    if let Some(windows) = &result.windows {
        if windows.is_empty() {
            writeln!(output, "No matching windows").unwrap();
        }
        for window in windows {
            let bounds = window.bounds;
            writeln!(
                output,
                "{} app={} title={:?} bounds={},{} {}x{} display={}",
                window.id,
                window.app,
                window.title,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                window.display_id.as_deref().unwrap_or("none")
            )
            .unwrap();
        }
        append_diagnostics(&mut output, result);
        return output;
    }

    if let Some(capture) = &result.capture {
        append_capture_metadata(&mut output, capture);
        if result.data.is_some() {
            return output;
        }
    }

    if let Some(found) = result.found {
        if found {
            writeln!(
                output,
                "match x={} y={} width={} height={} score={}",
                result.x.unwrap_or_default(),
                result.y.unwrap_or_default(),
                result.width.unwrap_or_default(),
                result.height.unwrap_or_default(),
                result.score.unwrap_or_default()
            )
            .unwrap();
        } else {
            writeln!(output, "No image match").unwrap();
        }
        if let Some(matches) = &result.matches {
            for matched in matches {
                writeln!(
                    output,
                    "candidate x={} y={} width={} height={} score={} scale={}",
                    matched.x,
                    matched.y,
                    matched.width,
                    matched.height,
                    matched.score,
                    matched.scale
                )
                .unwrap();
            }
        }
        append_diagnostics(&mut output, result);
        return output;
    }

    if let Some(elements) = &result.elements {
        writeln!(output, "{} matching UI element(s)", elements.len()).unwrap();
        for element in elements {
            writeln!(output, "role={} title={:?}", element.role, element.title).unwrap();
        }
        append_diagnostics(&mut output, result);
        return output;
    }

    if let (Some(w), Some(h)) = (result.width, result.height) {
        writeln!(output, "{}x{}", w, h).unwrap();
        return output;
    }

    if let (Some(x), Some(y)) = (result.x, result.y) {
        writeln!(output, "{},{}", x, y).unwrap();
        return output;
    }

    if let (Some(enabled), Some(triggered)) = (result.enabled, result.triggered) {
        writeln!(output, "enabled={} triggered={}", enabled, triggered).unwrap();
        return output;
    }

    append_diagnostics(&mut output, result);
    writeln!(output, "OK").unwrap();
    output
}

fn append_capabilities(output: &mut String, result: &AgentResult) {
    let capabilities = result.capabilities.as_ref().unwrap();
    writeln!(
        output,
        "capabilities contract={} state_schema={} platform={}",
        capabilities.agent_contract_version,
        capabilities.state_schema_version,
        capabilities.platform
    )
    .unwrap();
    for (name, feature) in &capabilities.features {
        write!(
            output,
            "capability {} supported={} status={} permission={}",
            name,
            feature.supported,
            serde_json::to_string(&feature.status)
                .unwrap()
                .trim_matches('"'),
            serde_json::to_string(&feature.permission)
                .unwrap()
                .trim_matches('"')
        )
        .unwrap();
        if let Some(backend) = &feature.backend {
            write!(output, " backend={backend}").unwrap();
        }
        if let Some(detail) = &feature.detail {
            write!(output, " detail={detail:?}").unwrap();
        }
        writeln!(output).unwrap();
    }
}

fn append_preflight(output: &mut String, result: &AgentResult) {
    let preflight = result.preflight.as_ref().unwrap();
    writeln!(output, "preflight ready={}", preflight.ready).unwrap();
    for check in &preflight.checks {
        write!(
            output,
            "check {} status={}",
            check.check,
            serde_json::to_string(&check.status)
                .unwrap()
                .trim_matches('"')
        )
        .unwrap();
        if let Some(code) = &check.code {
            write!(output, " code={code}").unwrap();
        }
        if let Some(message) = &check.message {
            write!(output, " message={message:?}").unwrap();
        }
        writeln!(output).unwrap();
    }
}

fn append_snapshot(output: &mut String, result: &AgentResult) {
    let snapshot = result.snapshot.as_ref().unwrap();
    writeln!(
        output,
        "snapshot schema={} revision={} timestamp_ms={}",
        snapshot.schema_version, snapshot.state_version, snapshot.timestamp_ms
    )
    .unwrap();

    let append_error = |output: &mut String, component: &str| {
        if let Some(error) = snapshot
            .errors
            .iter()
            .find(|error| error.component == component)
        {
            writeln!(
                output,
                "component {} status=error code={} message={:?}",
                component,
                error.code.as_str(),
                error.message
            )
            .unwrap();
        } else {
            writeln!(output, "component {component} status=error").unwrap();
        }
    };

    if snapshot.requested_scope.displays {
        if snapshot.effective_scope.displays {
            writeln!(
                output,
                "component displays status=success count={}",
                snapshot.displays.as_ref().map_or(0, Vec::len)
            )
            .unwrap();
        } else {
            append_error(output, "displays");
        }
    }

    if snapshot.requested_scope.windows {
        if snapshot.effective_scope.windows {
            writeln!(
                output,
                "component windows status=success count={}",
                snapshot.windows.as_ref().map_or(0, Vec::len)
            )
            .unwrap();
        } else {
            append_error(output, "windows");
        }
    }

    if snapshot.requested_scope.cursor {
        if snapshot.effective_scope.cursor {
            if let Some(cursor) = snapshot.cursor {
                writeln!(
                    output,
                    "component cursor status=success x={} y={}",
                    cursor.x, cursor.y
                )
                .unwrap();
            } else {
                writeln!(output, "component cursor status=success").unwrap();
            }
        } else {
            append_error(output, "cursor");
        }
    }

    if snapshot.requested_scope.accessibility.is_some() {
        if snapshot.effective_scope.accessibility {
            writeln!(
                output,
                "component accessibility status=success truncated={}",
                snapshot
                    .accessibility
                    .as_ref()
                    .is_some_and(|accessibility| accessibility.truncated)
            )
            .unwrap();
        } else {
            append_error(output, "accessibility");
        }
    }

    if snapshot.requested_scope.capture.is_some() {
        if snapshot.effective_scope.capture {
            writeln!(output, "component capture status=success").unwrap();
            if let Some(capture) = &snapshot.capture {
                append_capture_metadata(output, &capture.metadata);
            }
        } else {
            append_error(output, "capture");
        }
    }
}

fn append_capture_metadata(output: &mut String, capture: &usehid::CaptureMetadata) {
    let bounds = capture.bounds;
    writeln!(
        output,
        "capture display={} bounds={},{} {}x{} pixels={}x{}",
        capture.display_id.as_deref().unwrap_or("none"),
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        capture.pixel_width,
        capture.pixel_height
    )
    .unwrap();
}

fn append_receipt(output: &mut String, result: &AgentResult) {
    let receipt = result.receipt.as_ref().unwrap();
    writeln!(
        output,
        "receipt action_id={} revision={} validated={}",
        receipt.action_id, receipt.state_version, receipt.validated
    )
    .unwrap();
    writeln!(
        output,
        "receipt submission={} verification={} cleanup={}",
        serde_json::to_string(&receipt.submission.status)
            .unwrap()
            .trim_matches('"'),
        serde_json::to_string(&receipt.verification.status)
            .unwrap()
            .trim_matches('"'),
        serde_json::to_string(&receipt.cleanup.status)
            .unwrap()
            .trim_matches('"')
    )
    .unwrap();
}

fn append_cancel(output: &mut String, result: &AgentResult) {
    let cancel = result.cancel.as_ref().unwrap();
    writeln!(
        output,
        "cancel action_id={} status={}",
        cancel.action_id,
        serde_json::to_string(&cancel.status)
            .unwrap()
            .trim_matches('"')
    )
    .unwrap();
}

fn append_diagnostics(output: &mut String, result: &AgentResult) {
    match &result.diagnostics {
        Some(usehid::agent::AgentDiagnostics::Match(diagnostics)) => writeln!(
            output,
            "diagnostics scales_attempted={} candidates_evaluated={}",
            diagnostics.scales_attempted, diagnostics.candidates_evaluated
        )
        .unwrap(),
        Some(usehid::agent::AgentDiagnostics::Wait(diagnostics)) => writeln!(
            output,
            "diagnostics attempts={} elapsed_ms={}",
            diagnostics.attempts, diagnostics.elapsed_ms
        )
        .unwrap(),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_result(json: &str) -> AgentResult {
        serde_json::from_str(json).expect("parse AgentResult fixture")
    }

    #[test]
    fn formats_capabilities_from_canonical_result_json() {
        let result = parse_result(
            r#"{
                "success":true,
                "error":null,
                "capabilities":{
                    "agent_contract_version":1,
                    "state_schema_version":2,
                    "platform":"test-os",
                    "features":{
                        "capture":{
                            "supported":false,
                            "status":"unavailable",
                            "permission":"denied",
                            "detail":"Screen recording permission is missing"
                        },
                        "mouse":{
                            "supported":true,
                            "status":"available",
                            "backend":"fixture",
                            "permission":"not_required"
                        }
                    }
                }
            }"#,
        );

        let output = format_human(&result);
        assert!(output.contains("capabilities contract=1 state_schema=2 platform=test-os"));
        assert!(output.contains(
            "capability capture supported=false status=unavailable permission=denied detail=\"Screen recording permission is missing\""
        ));
        assert!(output.contains(
            "capability mouse supported=true status=available permission=not_required backend=fixture"
        ));
    }

    #[test]
    fn formats_preflight_checks_from_canonical_result_json() {
        let result = parse_result(
            r#"{
                "success":true,
                "error":null,
                "preflight":{
                    "ready":false,
                    "checks":[
                        {"check":"schema","status":"passed"},
                        {
                            "check":"permission",
                            "status":"failed",
                            "code":"permission_denied",
                            "message":"Accessibility permission is required"
                        }
                    ]
                }
            }"#,
        );

        let output = format_human(&result);
        assert!(output.contains("preflight ready=false"));
        assert!(output.contains("check schema status=passed"));
        assert!(output.contains(
            "check permission status=failed code=permission_denied message=\"Accessibility permission is required\""
        ));
    }

    #[test]
    fn formats_snapshot_components_and_capture_without_base64() {
        const BASE64: &str = "iVBORw0KGgo-SECRET-FIXTURE-PAYLOAD";
        let result = parse_result(&format!(
            r#"{{
                "success":true,
                "error":null,
                "snapshot":{{
                    "schema_version":1,
                    "state_version":42,
                    "timestamp_ms":1234,
                    "requested_scope":{{
                        "displays":true,
                        "windows":true,
                        "cursor":true,
                        "accessibility":{{"depth":2}},
                        "capture":{{"display":"display-1"}}
                    }},
                    "effective_scope":{{
                        "displays":true,
                        "windows":false,
                        "cursor":true,
                        "accessibility":false,
                        "capture":true
                    }},
                    "displays":[],
                    "cursor":{{"x":10,"y":20}},
                    "capture":{{
                        "metadata":{{
                            "display_id":"display-1",
                            "bounds":{{"x":0,"y":0,"width":800,"height":600}},
                            "pixel_width":1600,
                            "pixel_height":1200
                        }},
                        "data":"{BASE64}"
                    }},
                    "errors":[
                        {{
                            "component":"windows",
                            "code":"permission_denied",
                            "message":"Window listing was denied"
                        }},
                        {{
                            "component":"accessibility",
                            "code":"backend_error",
                            "message":"Accessibility tree failed"
                        }}
                    ]
                }}
            }}"#
        ));

        let output = format_human(&result);
        assert!(output.contains("snapshot schema=1 revision=42 timestamp_ms=1234"));
        assert!(output.contains("component displays status=success count=0"));
        assert!(output.contains(
            "component windows status=error code=permission_denied message=\"Window listing was denied\""
        ));
        assert!(output.contains("component cursor status=success x=10 y=20"));
        assert!(output.contains(
            "component accessibility status=error code=backend_error message=\"Accessibility tree failed\""
        ));
        assert!(output.contains("component capture status=success"));
        assert!(output.contains("capture display=display-1 bounds=0,0 800x600 pixels=1600x1200"));
        assert!(!output.contains(BASE64));

        let json: serde_json::Value = serde_json::from_str(&format_json(&result)).unwrap();
        assert_eq!(json["snapshot"]["capture"]["data"], BASE64);
    }

    #[test]
    fn formats_failed_observation_snapshot() {
        let result = parse_result(
            r#"{
                "success":false,
                "error":"permission_denied",
                "message":"All requested observation components failed",
                "snapshot":{
                    "schema_version":1,
                    "state_version":8,
                    "timestamp_ms":99,
                    "requested_scope":{"displays":false,"windows":true,"cursor":false},
                    "effective_scope":{
                        "displays":false,
                        "windows":false,
                        "cursor":false,
                        "accessibility":false,
                        "capture":false
                    },
                    "errors":[{
                        "component":"windows",
                        "code":"permission_denied",
                        "message":"Denied"
                    }]
                }
            }"#,
        );

        let output = format_human(&result);
        assert!(output
            .contains("Error (permission_denied): All requested observation components failed"));
        assert!(output.contains("snapshot schema=1 revision=8 timestamp_ms=99"));
        assert!(output.contains("component windows status=error code=permission_denied"));
    }

    #[test]
    fn formats_receipt_on_verification_failure() {
        let result = parse_result(
            r#"{
                "success":false,
                "error":"verification_failed",
                "message":"Window verification failed",
                "receipt":{
                    "action_id":"action-7",
                    "state_version":9,
                    "validated":true,
                    "submission":{"status":"submitted"},
                    "verification":{"status":"failed"},
                    "cleanup":{"status":"passed"}
                }
            }"#,
        );

        let output = format_human(&result);
        assert!(output.contains("Error (verification_failed): Window verification failed"));
        assert!(output.contains("receipt action_id=action-7 revision=9 validated=true"));
        assert!(output.contains("receipt submission=submitted verification=failed cleanup=passed"));
    }

    #[test]
    fn formats_preflight_and_receipt_together_on_failure() {
        let result = parse_result(
            r#"{
                "success":false,
                "error":"target_not_found",
                "message":"Runtime preflight failed",
                "preflight":{
                    "ready":false,
                    "checks":[{
                        "check":"window",
                        "status":"failed",
                        "code":"target_not_found",
                        "message":"Window is gone"
                    }]
                },
                "receipt":{
                    "action_id":"action-8",
                    "state_version":3,
                    "validated":true,
                    "submission":{"status":"not_attempted"},
                    "verification":{"status":"failed"},
                    "cleanup":{"status":"not_needed"}
                }
            }"#,
        );

        let output = format_human(&result);
        assert!(output.contains("preflight ready=false"));
        assert!(output.contains("check window status=failed code=target_not_found"));
        assert!(output
            .contains("receipt submission=not_attempted verification=failed cleanup=not_needed"));
    }

    #[test]
    fn formats_cancel_status_from_canonical_result_json() {
        let result = parse_result(
            r#"{
                "success":true,
                "error":null,
                "cancel":{"action_id":"action-7","status":"already_signalled"}
            }"#,
        );

        assert_eq!(
            format_human(&result),
            "cancel action_id=action-7 status=already_signalled\n"
        );
    }
}
