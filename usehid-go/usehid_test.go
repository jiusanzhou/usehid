package usehid

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"sync"
	"testing"
)

type agentContract struct {
	Version int `json:"version"`
	Cases   []struct {
		Name    string         `json:"name"`
		Input   any            `json:"input"`
		Success bool           `json:"success"`
		Error   *string        `json:"error"`
		Fields  map[string]any `json:"fields"`
	} `json:"cases"`
}

func newTestAgent(t *testing.T) *AgentHID {
	t.Helper()
	agent, err := NewAgentHID()
	if err != nil {
		t.Fatalf("NewAgentHID: %v", err)
	}
	t.Cleanup(func() {
		if err := agent.Close(); err != nil {
			t.Errorf("Close: %v", err)
		}
	})
	return agent
}

func TestAgentV1Contract(t *testing.T) {
	fixture := filepath.Join("..", "fixtures", "agent", "v1", "contract.json")
	contents, err := os.ReadFile(fixture)
	if err != nil {
		t.Fatalf("read shared contract: %v", err)
	}
	var contract agentContract
	if err := json.Unmarshal(contents, &contract); err != nil {
		t.Fatalf("decode shared contract: %v", err)
	}
	if contract.Version != 1 || len(contract.Cases) == 0 {
		t.Fatalf("unexpected contract version or no cases: version=%d cases=%d", contract.Version, len(contract.Cases))
	}

	agent := newTestAgent(t)
	for _, testCase := range contract.Cases {
		t.Run(testCase.Name, func(t *testing.T) {
			request, ok := testCase.Input.(string)
			if !ok {
				encoded, err := json.Marshal(testCase.Input)
				if err != nil {
					t.Fatalf("marshal fixture input: %v", err)
				}
				request = string(encoded)
			}
			result, err := agent.ExecuteJSON(request)
			if err != nil {
				t.Fatalf("ExecuteJSON: %v", err)
			}
			if result.Success != testCase.Success {
				t.Fatalf("success=%v, want %v (result: %+v)", result.Success, testCase.Success, result)
			}
			wantError := ""
			if testCase.Error != nil {
				wantError = *testCase.Error
			}
			if result.Error != wantError {
				t.Errorf("error=%q, want %q", result.Error, wantError)
			}
			if testCase.Success && result.Message != "" {
				t.Errorf("successful result has message %q", result.Message)
			}
			if !testCase.Success && result.Message == "" {
				t.Error("failed result has no message")
			}
			if len(testCase.Fields) > 0 {
				encoded, err := json.Marshal(result)
				if err != nil {
					t.Fatalf("marshal result for field checks: %v", err)
				}
				var fields map[string]any
				if err := json.Unmarshal(encoded, &fields); err != nil {
					t.Fatalf("decode result for field checks: %v", err)
				}
				for field, expected := range testCase.Fields {
					if !reflect.DeepEqual(fields[field], expected) {
						t.Errorf("field %q=%v, want %v", field, fields[field], expected)
					}
				}
			}
		})
	}
}

func TestDisplayAndCaptureResponseFields(t *testing.T) {
	var result AgentResult
	data := []byte(`{
		"success": true,
		"error": null,
		"displays": [{"id":"left","bounds":{"x":-1920,"y":-100,"width":1920,"height":1080},"primary":false}],
		"capture": {"display_id":"left","bounds":{"x":-1920,"y":-100,"width":1920,"height":1080},"pixel_width":3840,"pixel_height":2160},
		"windows": [{"id":"42","title":"Fixture","app":"Tests","bounds":{"x":-100,"y":0,"width":200,"height":100},"display_id":"left"}],
		"diagnostics": {"attempts":0,"elapsed_ms":0},
		"valid": true
	}`)
	if err := json.Unmarshal(data, &result); err != nil {
		t.Fatalf("decode response: %v", err)
	}
	if len(result.Displays) != 1 || result.Displays[0].Bounds.X != -1920 {
		t.Fatalf("display fields were not retained: %+v", result.Displays)
	}
	if result.Capture == nil || result.Capture.PixelWidth != 3840 || result.Capture.DisplayID != "left" {
		t.Fatalf("capture fields were not retained: %+v", result.Capture)
	}
	if len(result.Windows) != 1 || result.Windows[0].DisplayID != "left" {
		t.Fatalf("window display ID was not retained: %+v", result.Windows)
	}
	if result.Valid == nil || !*result.Valid {
		t.Fatalf("valid field was not retained: %+v", result.Valid)
	}
	if result.Diagnostics == nil || result.Diagnostics.Attempts == nil || *result.Diagnostics.Attempts != 0 || result.Diagnostics.ElapsedMs == nil || *result.Diagnostics.ElapsedMs != 0 {
		t.Fatalf("wait diagnostics were not retained: %+v", result.Diagnostics)
	}
}

func roundTripJSON[T any](t *testing.T, input string) T {
	t.Helper()

	var decoded T
	if err := json.Unmarshal([]byte(input), &decoded); err != nil {
		t.Fatalf("decode JSON: %v", err)
	}
	encoded, err := json.Marshal(decoded)
	if err != nil {
		t.Fatalf("marshal decoded JSON: %v", err)
	}

	var decodedAgain T
	if err := json.Unmarshal(encoded, &decodedAgain); err != nil {
		t.Fatalf("decode marshaled JSON: %v", err)
	}
	if !reflect.DeepEqual(decodedAgain, decoded) {
		t.Fatalf("decode-marshal-decode changed value:\nfirst:  %#v\nsecond: %#v", decoded, decodedAgain)
	}

	var originalFields any
	if err := json.Unmarshal([]byte(input), &originalFields); err != nil {
		t.Fatalf("decode original field comparison: %v", err)
	}
	var roundTrippedFields any
	if err := json.Unmarshal(encoded, &roundTrippedFields); err != nil {
		t.Fatalf("decode round-trip field comparison: %v", err)
	}
	if !reflect.DeepEqual(roundTrippedFields, originalFields) {
		t.Fatalf("round trip changed JSON fields:\noriginal: %s\nencoded: %s", input, encoded)
	}
	return decoded
}

func TestEngineResponseRoundTrip(t *testing.T) {
	result := roundTripJSON[AgentResult](t, `{
		"success": true,
		"capabilities": {
			"agent_contract_version": 1,
			"state_schema_version": 2,
			"platform": "fixture",
			"features": {
				"mouse": {
					"supported": false,
					"status": "unavailable",
					"backend": "test_backend",
					"permission": "denied",
					"detail": "permission denied"
				}
			}
		},
		"preflight": {
			"ready": false,
			"checks": [
				{"check":"schema","status":"failed","code":"invalid_params","message":"bad request"},
				{"check":"runtime","status":"unknown"}
			]
		},
		"snapshot": {
			"schema_version": 1,
			"state_version": 0,
			"timestamp_ms": 0,
			"requested_scope": {
				"displays": false,
				"windows": true,
				"cursor": false,
				"accessibility": {"depth":1,"max_elements":10,"app":"Fixture"},
				"capture": {"region":{"x":-10,"y":20,"width":200,"height":100},"max_bytes":1024}
			},
			"effective_scope": {"displays":false,"windows":true,"cursor":true,"accessibility":false,"capture":true},
			"displays": [],
			"windows": [{"id":"42","title":"Fixture","app":"Tests","bounds":{"x":-10,"y":20,"width":200,"height":100},"display_id":"left"}],
			"cursor": {"x":0,"y":0},
			"accessibility": {"tree":{"role":"window","title":"Fixture"},"truncated":false},
			"capture": {
				"metadata": {"display_id":"left","bounds":{"x":-10,"y":20,"width":200,"height":100},"pixel_width":400,"pixel_height":200},
				"data": "iVBORw0KGgo="
			},
			"errors": [{"component":"displays","code":"backend_error","message":"not available"}]
		},
		"receipt": {
			"action_id": "fixture-1",
			"state_version": 0,
			"validated": false,
			"submission": {"status":"partial"},
			"verification": {"status":"not_requested"},
			"cleanup": {"status":"failed"}
		},
		"cancel": {"action_id":"fixture-1","status":"not_active"}
	}`)

	if result.Capabilities == nil || result.Capabilities.Features["mouse"].Backend == nil || *result.Capabilities.Features["mouse"].Backend != "test_backend" {
		t.Fatalf("capability fields were not retained: %+v", result.Capabilities)
	}
	if result.Preflight == nil || len(result.Preflight.Checks) != 2 || result.Preflight.Checks[0].Code == nil || *result.Preflight.Checks[0].Code != "invalid_params" {
		t.Fatalf("preflight fields were not retained: %+v", result.Preflight)
	}
	if result.Snapshot == nil || result.Snapshot.Displays == nil || len(*result.Snapshot.Displays) != 0 {
		t.Fatalf("present empty displays were not retained: %+v", result.Snapshot)
	}
	if result.Snapshot.RequestedScope.Displays == nil || *result.Snapshot.RequestedScope.Displays {
		t.Fatalf("explicit false scope was not retained: %+v", result.Snapshot.RequestedScope.Displays)
	}
	if result.Snapshot.TimestampMs != 0 || result.Snapshot.Cursor == nil || result.Snapshot.Cursor.X != 0 {
		t.Fatalf("zero-valued snapshot fields were not retained: %+v", result.Snapshot)
	}
	if result.Receipt == nil || result.Receipt.Validated || result.Receipt.Submission.Status != SubmissionStatusPartial || result.Receipt.Verification.Status != VerificationStatusNotRequested || result.Receipt.Cleanup.Status != CleanupStatusFailed {
		t.Fatalf("receipt fields were not retained: %+v", result.Receipt)
	}
	if result.Cancel == nil || result.Cancel.Status != CancelStatusNotActive {
		t.Fatalf("cancel outcome was not retained: %+v", result.Cancel)
	}
}

func TestEngineResponseOmitsOptionalFields(t *testing.T) {
	result := roundTripJSON[AgentResult](t, `{
		"success": true,
		"capabilities": {
			"agent_contract_version": 1,
			"state_schema_version": 1,
			"platform": "fixture",
			"features": {"mouse":{"supported":false,"status":"unavailable","permission":"unknown"}}
		},
		"preflight": {"ready":false,"checks":[{"check":"schema","status":"not_run"}]},
		"snapshot": {
			"schema_version": 1,
			"state_version": 0,
			"timestamp_ms": 0,
			"requested_scope": {},
			"effective_scope": {"displays":false,"windows":false,"cursor":false,"accessibility":false,"capture":false},
			"errors": []
		}
	}`)

	capability := result.Capabilities.Features["mouse"]
	if capability.Backend != nil || capability.Detail != nil {
		t.Fatalf("omitted capability fields became present: %+v", capability)
	}
	if result.Preflight.Checks[0].Code != nil || result.Preflight.Checks[0].Message != nil {
		t.Fatalf("omitted preflight fields became present: %+v", result.Preflight.Checks[0])
	}
	scope := result.Snapshot.RequestedScope
	if scope.Displays != nil || scope.Windows != nil || scope.Cursor != nil || scope.Accessibility != nil || scope.Capture != nil {
		t.Fatalf("omitted observation scope fields became present: %+v", scope)
	}
	if result.Snapshot.Displays != nil || result.Snapshot.Windows != nil || result.Snapshot.Cursor != nil || result.Snapshot.Accessibility != nil || result.Snapshot.Capture != nil {
		t.Fatalf("omitted snapshot components became present: %+v", result.Snapshot)
	}
	if result.Receipt != nil || result.Cancel != nil {
		t.Fatalf("omitted action outcomes became present: receipt=%+v cancel=%+v", result.Receipt, result.Cancel)
	}

	displayScope := roundTripJSON[ObservationScope](t, `{"capture":{"display":"left","max_bytes":1024}}`)
	if displayScope.Capture == nil || displayScope.Capture.Display == nil || *displayScope.Capture.Display != "left" || displayScope.Capture.Region != nil {
		t.Fatalf("display capture scope was not retained: %+v", displayScope.Capture)
	}
}

func TestActOptionsRoundTrip(t *testing.T) {
	type actOptions struct {
		Preconditions *ActPreconditions    `json:"preconditions,omitempty"`
		Verify        *VerificationOptions `json:"verify,omitempty"`
	}

	options := roundTripJSON[actOptions](t, `{
		"preconditions": {
			"state_version": 0,
			"window": {"id":"42","title":"","app":"","bounds":{"x":0,"y":0,"width":0,"height":0}}
		},
		"verify": {
			"window": {"id":"42","exists":false},
			"timeout_ms": 0,
			"poll_interval_ms": 0
		}
	}`)
	if options.Preconditions.StateVersion == nil || *options.Preconditions.StateVersion != 0 {
		t.Fatalf("zero state version was not retained: %+v", options.Preconditions.StateVersion)
	}
	if options.Preconditions.Window.Title == nil || *options.Preconditions.Window.Title != "" || options.Preconditions.Window.Bounds == nil {
		t.Fatalf("window preconditions were not retained: %+v", options.Preconditions.Window)
	}
	if options.Verify.Window.Exists == nil || *options.Verify.Window.Exists || options.Verify.TimeoutMs == nil || *options.Verify.TimeoutMs != 0 || options.Verify.PollIntervalMs == nil || *options.Verify.PollIntervalMs != 0 {
		t.Fatalf("verification options were not retained: %+v", options.Verify)
	}

	omitted := roundTripJSON[actOptions](t, `{"preconditions":{},"verify":{"window":{"id":"42"}}}`)
	if omitted.Preconditions.StateVersion != nil || omitted.Preconditions.Window != nil {
		t.Fatalf("omitted preconditions became present: %+v", omitted.Preconditions)
	}
	if omitted.Verify.Window.Exists != nil || omitted.Verify.Window.Title != nil || omitted.Verify.Window.App != nil || omitted.Verify.Window.Bounds != nil || omitted.Verify.TimeoutMs != nil || omitted.Verify.PollIntervalMs != nil {
		t.Fatalf("omitted verification options became present: %+v", omitted.Verify)
	}

	attributes := roundTripJSON[WindowVerification](t, `{"id":"42","exists":true,"title":"","app":"","bounds":{"x":0,"y":0,"width":0,"height":0}}`)
	if attributes.Exists == nil || !*attributes.Exists || attributes.Title == nil || *attributes.Title != "" || attributes.App == nil || *attributes.App != "" || attributes.Bounds == nil {
		t.Fatalf("window verification attributes were not retained: %+v", attributes)
	}
}

func TestExecuteUsesSameContract(t *testing.T) {
	agent := newTestAgent(t)
	result, err := agent.Execute(map[string]any{
		"action":  "failsafe_status",
		"unknown": true,
	})
	if err != nil {
		t.Fatalf("Execute: %v", err)
	}
	if result.Success || result.Error != "invalid_params" {
		t.Fatalf("unexpected result: %+v", result)
	}
}

func TestCloseIsIdempotentAndExecuteAfterCloseFails(t *testing.T) {
	agent := newTestAgent(t)
	if err := agent.Close(); err != nil {
		t.Fatalf("first Close: %v", err)
	}
	if err := agent.Close(); err != nil {
		t.Fatalf("second Close: %v", err)
	}
	if _, err := agent.ExecuteJSON(`{"action":"failsafe_status"}`); !errors.Is(err, ErrClosed) {
		t.Fatalf("ExecuteJSON after Close error=%v, want ErrClosed", err)
	}
	if _, err := agent.Execute(map[string]any{"action": "failsafe_status"}); !errors.Is(err, ErrClosed) {
		t.Fatalf("Execute after Close error=%v, want ErrClosed", err)
	}
	var nilAgent *AgentHID
	if err := nilAgent.Close(); err != nil {
		t.Fatalf("nil Close: %v", err)
	}
	if _, err := nilAgent.ExecuteJSON(`{}`); !errors.Is(err, ErrClosed) {
		t.Fatalf("nil ExecuteJSON error=%v, want ErrClosed", err)
	}
}

func TestConcurrentExecuteAndClose(t *testing.T) {
	agent := newTestAgent(t)
	const workers = 8
	const requestsPerWorker = 25

	start := make(chan struct{})
	var workersReady sync.WaitGroup
	var workersDone sync.WaitGroup
	workersReady.Add(workers)
	workersDone.Add(workers)
	errorsSeen := make(chan error, workers)
	for i := 0; i < workers; i++ {
		go func() {
			defer workersDone.Done()
			workersReady.Done()
			<-start
			for j := 0; j < requestsPerWorker; j++ {
				result, err := agent.ExecuteJSON(`{"action":"failsafe_status"}`)
				if errors.Is(err, ErrClosed) {
					return
				}
				if err != nil {
					errorsSeen <- err
					return
				}
				if !result.Success {
					errorsSeen <- errors.New("failsafe_status failed: " + result.Message)
					return
				}
			}
		}()
	}
	workersReady.Wait()
	close(start)
	if err := agent.Close(); err != nil {
		t.Fatalf("Close during Execute: %v", err)
	}
	workersDone.Wait()
	close(errorsSeen)
	for err := range errorsSeen {
		t.Errorf("concurrent Execute: %v", err)
	}
	if _, err := agent.ExecuteJSON(`{"action":"failsafe_status"}`); !errors.Is(err, ErrClosed) {
		t.Fatalf("ExecuteJSON after concurrent Close error=%v, want ErrClosed", err)
	}
}

func TestNULRequestIsRejectedBeforeFFI(t *testing.T) {
	agent := newTestAgent(t)
	if _, err := agent.ExecuteJSON("{\x00}"); err == nil {
		t.Fatal("ExecuteJSON accepted a request containing NUL")
	}
}
