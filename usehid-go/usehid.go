// Package usehid provides Go bindings for the useHID Agent v1 JSON API.
//
// Version 0.2.0 executes requests through the Rust usehid_core::AgentHID
// implementation. Actions are passed as JSON without redefining their contract
// in Go. AgentHID is safe for concurrent use; Close waits for active calls and
// later calls return ErrClosed.
package usehid

/*
#cgo CFLAGS: -I${SRCDIR}/../usehid-ffi/include
#cgo LDFLAGS: -lusehid_ffi
#cgo darwin LDFLAGS: -framework CoreFoundation -framework CoreGraphics -framework ApplicationServices -framework ImageIO -framework IOKit
#cgo linux LDFLAGS: -lX11 -lpthread -ldl -lm
#cgo windows LDFLAGS: -luser32 -lgdi32 -lole32 -loleaut32 -lpropsys -lruntimeobject -lsynchronization -lws2_32 -luserenv -lbcrypt -lntdll

#include <stdlib.h>
#include "usehid.h"
*/
import "C"

import (
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"sync"
	"unsafe"
)

const (
	// Version is the Go binding API version.
	Version = "0.2.0"
	// AgentABIVersion is the C ABI version required by this Go package.
	AgentABIVersion uint32 = 1
)

var (
	// ErrClosed is returned when Execute or ExecuteJSON is called after Close.
	ErrClosed = errors.New("usehid: agent is closed")
	// ErrFFI is returned when the native library cannot complete an FFI call.
	ErrFFI = errors.New("usehid: native FFI call failed")
)

// AgentHID executes Agent v1 actions through the Rust core.
//
// The handle is owned by this object. Execute and ExecuteJSON hold a read lock
// throughout native execution, while Close holds the write lock and frees the
// handle exactly once. Rust serializes execution with a mutex, so concurrent
// calls are safe but do not execute simultaneously.
type AgentHID struct {
	mu     sync.RWMutex
	handle *C.UsehidAgent
}

// NewAgentHID creates an agent and verifies the native C ABI version.
func NewAgentHID() (*AgentHID, error) {
	if version := uint32(C.usehid_agent_abi_version()); version != AgentABIVersion {
		return nil, fmt.Errorf("usehid: C ABI version mismatch: Go requires %d, library provides %d", AgentABIVersion, version)
	}
	handle := C.usehid_agent_create()
	if handle == nil {
		return nil, fmt.Errorf("%w: could not create agent", ErrFFI)
	}
	return &AgentHID{handle: handle}, nil
}

// Close destroys the native agent. It is idempotent and safe to call while
// other goroutines are executing requests. It waits for those requests first.
func (a *AgentHID) Close() error {
	if a == nil {
		return nil
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.handle == nil {
		return nil
	}
	C.usehid_agent_close(a.handle)
	a.handle = nil
	return nil
}

// Execute marshals action and executes it using the core Agent v1 contract.
// The returned error reports Go/native transport or lifecycle failures; action
// failures are represented by AgentResult.Success and AgentResult.Error.
func (a *AgentHID) Execute(action map[string]any) (AgentResult, error) {
	request, err := json.Marshal(action)
	if err != nil {
		return AgentResult{}, fmt.Errorf("usehid: marshal action: %w", err)
	}
	return a.ExecuteJSON(string(request))
}

// ExecuteJSON executes one Agent v1 JSON request. Action validation and action
// errors use the exact core JSON result contract. A non-nil Go error indicates
// that no core AgentResult was available.
func (a *AgentHID) ExecuteJSON(request string) (AgentResult, error) {
	if strings.IndexByte(request, 0) >= 0 {
		return AgentResult{}, errors.New("usehid: JSON request contains a NUL byte")
	}

	nativeRequest := C.CString(request)
	defer C.free(unsafe.Pointer(nativeRequest))

	if a == nil {
		return AgentResult{}, ErrClosed
	}
	a.mu.RLock()
	defer a.mu.RUnlock()
	if a.handle == nil {
		return AgentResult{}, ErrClosed
	}

	nativeResult := C.usehid_agent_execute_json(a.handle, nativeRequest)
	if nativeResult == nil {
		return AgentResult{}, ErrFFI
	}
	// C.GoString copies the bytes into Go before Rust releases its allocation.
	response := C.GoString(nativeResult)
	C.usehid_agent_string_free(nativeResult)

	var result AgentResult
	if err := json.Unmarshal([]byte(response), &result); err != nil {
		return AgentResult{}, fmt.Errorf("usehid: decode native response: %w", err)
	}
	return result, nil
}

// AgentResult is the result of an Agent v1 action. Optional fields use pointers
// where a zero value differs from an omitted value in the JSON contract.
type AgentResult struct {
	Success      bool                `json:"success"`
	Error        string              `json:"error,omitempty"`
	Message      string              `json:"message,omitempty"`
	X            *int32              `json:"x,omitempty"`
	Y            *int32              `json:"y,omitempty"`
	Width        *uint32             `json:"width,omitempty"`
	Height       *uint32             `json:"height,omitempty"`
	Enabled      *bool               `json:"enabled,omitempty"`
	Triggered    *bool               `json:"triggered,omitempty"`
	Data         string              `json:"data,omitempty"`
	Tree         *UIElement          `json:"tree,omitempty"`
	Elements     []UIElement         `json:"elements,omitempty"`
	Windows      []WindowInfo        `json:"windows,omitempty"`
	Displays     []DisplayInfo       `json:"displays,omitempty"`
	Capture      *CaptureMetadata    `json:"capture,omitempty"`
	Found        *bool               `json:"found,omitempty"`
	Score        *float64            `json:"score,omitempty"`
	Matches      []ImageMatch        `json:"matches,omitempty"`
	Diagnostics  *MatchDiagnostics   `json:"diagnostics,omitempty"`
	Valid        *bool               `json:"valid,omitempty"`
	Capabilities *EngineCapabilities `json:"capabilities,omitempty"`
	Preflight    *PreflightResult    `json:"preflight,omitempty"`
	Snapshot     *StateSnapshot      `json:"snapshot,omitempty"`
	Receipt      *ActionReceipt      `json:"receipt,omitempty"`
	Cancel       *CancelOutcome      `json:"cancel,omitempty"`
}

// CapabilityStatus describes the runtime availability of an engine feature.
type CapabilityStatus string

const (
	CapabilityStatusAvailable   CapabilityStatus = "available"
	CapabilityStatusUnavailable CapabilityStatus = "unavailable"
	CapabilityStatusUnknown     CapabilityStatus = "unknown"
)

// PermissionStatus describes the permission needed to use an engine feature.
type PermissionStatus string

const (
	PermissionStatusGranted       PermissionStatus = "granted"
	PermissionStatusDenied        PermissionStatus = "denied"
	PermissionStatusNotRequired   PermissionStatus = "not_required"
	PermissionStatusUnknown       PermissionStatus = "unknown"
	PermissionStatusNotApplicable PermissionStatus = "not_applicable"
)

// FeatureCapability describes support, runtime status, and permissions for one
// engine feature. Backend and Detail are pointers to preserve omitted values.
type FeatureCapability struct {
	Supported  bool             `json:"supported"`
	Status     CapabilityStatus `json:"status"`
	Backend    *string          `json:"backend,omitempty"`
	Permission PermissionStatus `json:"permission"`
	Detail     *string          `json:"detail,omitempty"`
}

// EngineCapabilities reports the engine contract versions and feature support.
type EngineCapabilities struct {
	AgentContractVersion uint32                       `json:"agent_contract_version"`
	StateSchemaVersion   uint32                       `json:"state_schema_version"`
	Platform             string                       `json:"platform"`
	Features             map[string]FeatureCapability `json:"features"`
}

// PreflightCheckStatus describes the outcome of one preflight check.
type PreflightCheckStatus string

const (
	PreflightCheckStatusPassed  PreflightCheckStatus = "passed"
	PreflightCheckStatusFailed  PreflightCheckStatus = "failed"
	PreflightCheckStatusUnknown PreflightCheckStatus = "unknown"
	PreflightCheckStatusNotRun  PreflightCheckStatus = "not_run"
)

// PreflightCheck reports one validation or runtime readiness check.
type PreflightCheck struct {
	Check   string               `json:"check"`
	Status  PreflightCheckStatus `json:"status"`
	Code    *string              `json:"code,omitempty"`
	Message *string              `json:"message,omitempty"`
}

// PreflightResult reports whether an action is ready and all performed checks.
type PreflightResult struct {
	Ready  bool             `json:"ready"`
	Checks []PreflightCheck `json:"checks"`
}

// SubmissionStatus describes how completely a mutation was submitted.
type SubmissionStatus string

const (
	SubmissionStatusNotAttempted  SubmissionStatus = "not_attempted"
	SubmissionStatusEmitted       SubmissionStatus = "emitted"
	SubmissionStatusSubmitted     SubmissionStatus = "submitted"
	SubmissionStatusPartial       SubmissionStatus = "partial"
	SubmissionStatusUnknown       SubmissionStatus = "unknown"
	SubmissionStatusNotApplicable SubmissionStatus = "not_applicable"
)

// VerificationStatus describes the result of post-action verification.
type VerificationStatus string

const (
	VerificationStatusNotRequested VerificationStatus = "not_requested"
	VerificationStatusPassed       VerificationStatus = "passed"
	VerificationStatusFailed       VerificationStatus = "failed"
)

// CleanupStatus describes the result of post-action cleanup.
type CleanupStatus string

const (
	CleanupStatusNotNeeded CleanupStatus = "not_needed"
	CleanupStatusPassed    CleanupStatus = "passed"
	CleanupStatusFailed    CleanupStatus = "failed"
)

// SubmissionReceipt reports action submission independently of verification.
type SubmissionReceipt struct {
	Status SubmissionStatus `json:"status"`
}

// VerificationReceipt reports the outcome of requested verification.
type VerificationReceipt struct {
	Status VerificationStatus `json:"status"`
}

// CleanupReceipt reports the outcome of action cleanup.
type CleanupReceipt struct {
	Status CleanupStatus `json:"status"`
}

// ActionReceipt correlates an action with its submission and follow-up status.
type ActionReceipt struct {
	ActionID     string              `json:"action_id"`
	StateVersion uint64              `json:"state_version"`
	Validated    bool                `json:"validated"`
	Submission   SubmissionReceipt   `json:"submission"`
	Verification VerificationReceipt `json:"verification"`
	Cleanup      CleanupReceipt      `json:"cleanup"`
}

// CancelStatus describes the outcome of a cancellation request.
type CancelStatus string

const (
	CancelStatusSignalled        CancelStatus = "signalled"
	CancelStatusAlreadySignalled CancelStatus = "already_signalled"
	CancelStatusNotActive        CancelStatus = "not_active"
)

// CancelOutcome reports the cancellation status for an action ID.
type CancelOutcome struct {
	ActionID string       `json:"action_id"`
	Status   CancelStatus `json:"status"`
}

// WindowPrecondition identifies window state required before an act request.
type WindowPrecondition struct {
	ID     string        `json:"id"`
	Title  *string       `json:"title,omitempty"`
	App    *string       `json:"app,omitempty"`
	Bounds *WindowBounds `json:"bounds,omitempty"`
}

// ActPreconditions identifies state required before an act request. A pointer
// StateVersion preserves the difference between omitted and version zero.
type ActPreconditions struct {
	StateVersion *uint64             `json:"state_version,omitempty"`
	Window       *WindowPrecondition `json:"window,omitempty"`
}

// WindowVerification identifies window state to verify after an act request.
type WindowVerification struct {
	ID     string        `json:"id"`
	Exists *bool         `json:"exists,omitempty"`
	Title  *string       `json:"title,omitempty"`
	App    *string       `json:"app,omitempty"`
	Bounds *WindowBounds `json:"bounds,omitempty"`
}

// VerificationOptions configures post-action window verification.
type VerificationOptions struct {
	Window         WindowVerification `json:"window"`
	TimeoutMs      *uint64            `json:"timeout_ms,omitempty"`
	PollIntervalMs *uint64            `json:"poll_interval_ms,omitempty"`
}

// AccessibilityScope limits accessibility observation work.
type AccessibilityScope struct {
	Depth       *uint32 `json:"depth,omitempty"`
	MaxElements *uint64 `json:"max_elements,omitempty"`
	App         *string `json:"app,omitempty"`
}

// CaptureRegion is a logical desktop rectangle requested for capture.
type CaptureRegion struct {
	X      int32  `json:"x"`
	Y      int32  `json:"y"`
	Width  uint32 `json:"width"`
	Height uint32 `json:"height"`
}

// CaptureScope selects one display or region and an optional capture byte limit.
type CaptureScope struct {
	Display  *string        `json:"display,omitempty"`
	Region   *CaptureRegion `json:"region,omitempty"`
	MaxBytes *uint64        `json:"max_bytes,omitempty"`
}

// ObservationScope selects state snapshot components. Displays, Windows, and
// Cursor default to true in the engine, so pointers preserve omitted vs false.
type ObservationScope struct {
	Displays      *bool               `json:"displays,omitempty"`
	Windows       *bool               `json:"windows,omitempty"`
	Cursor        *bool               `json:"cursor,omitempty"`
	Accessibility *AccessibilityScope `json:"accessibility,omitempty"`
	Capture       *CaptureScope       `json:"capture,omitempty"`
}

// EffectiveObservationScope reports components successfully observed.
type EffectiveObservationScope struct {
	Displays      bool `json:"displays"`
	Windows       bool `json:"windows"`
	Cursor        bool `json:"cursor"`
	Accessibility bool `json:"accessibility"`
	Capture       bool `json:"capture"`
}

// CursorState is the cursor position in global logical desktop coordinates.
type CursorState struct {
	X int32 `json:"x"`
	Y int32 `json:"y"`
}

// AccessibilityObservation contains an accessibility tree and truncation flag.
type AccessibilityObservation struct {
	Tree      UIElement `json:"tree"`
	Truncated bool      `json:"truncated"`
}

// CaptureObservation contains base64 PNG data and its coordinate metadata.
type CaptureObservation struct {
	Metadata CaptureMetadata `json:"metadata"`
	Data     string          `json:"data"`
}

// ObservationError reports a component failure without discarding other state.
type ObservationError struct {
	Component string `json:"component"`
	Code      string `json:"code"`
	Message   string `json:"message"`
}

// StateSnapshot is a versioned observation with independently optional
// components. Pointer slices distinguish omitted components from empty results.
type StateSnapshot struct {
	SchemaVersion  uint32                    `json:"schema_version"`
	StateVersion   uint64                    `json:"state_version"`
	TimestampMs    uint64                    `json:"timestamp_ms"`
	RequestedScope ObservationScope          `json:"requested_scope"`
	EffectiveScope EffectiveObservationScope `json:"effective_scope"`
	Displays       *[]DisplayInfo            `json:"displays,omitempty"`
	Windows        *[]WindowInfo             `json:"windows,omitempty"`
	Cursor         *CursorState              `json:"cursor,omitempty"`
	Accessibility  *AccessibilityObservation `json:"accessibility,omitempty"`
	Capture        *CaptureObservation       `json:"capture,omitempty"`
	Errors         []ObservationError        `json:"errors"`
}

// UIElement represents an accessibility UI element.
type UIElement struct {
	Role        string      `json:"role"`
	Title       string      `json:"title,omitempty"`
	Value       string      `json:"value,omitempty"`
	Description string      `json:"description,omitempty"`
	Bounds      *Bounds     `json:"bounds,omitempty"`
	Children    []UIElement `json:"children,omitempty"`
	Actions     []string    `json:"actions,omitempty"`
}

// Bounds represents a logical bounding rectangle.
type Bounds struct {
	X      float64 `json:"x"`
	Y      float64 `json:"y"`
	Width  float64 `json:"width"`
	Height float64 `json:"height"`
}

// WindowInfo describes a native desktop window.
type WindowInfo struct {
	ID        string       `json:"id"`
	Title     string       `json:"title"`
	App       string       `json:"app"`
	Bounds    WindowBounds `json:"bounds"`
	DisplayID string       `json:"display_id,omitempty"`
}

// DisplayInfo describes an active display in global logical desktop coordinates.
type DisplayInfo struct {
	ID      string       `json:"id"`
	Bounds  WindowBounds `json:"bounds"`
	Primary bool         `json:"primary"`
}

// CaptureMetadata maps captured PNG pixels back to logical desktop coordinates.
type CaptureMetadata struct {
	DisplayID   string       `json:"display_id,omitempty"`
	Bounds      WindowBounds `json:"bounds"`
	PixelWidth  uint32       `json:"pixel_width"`
	PixelHeight uint32       `json:"pixel_height"`
}

// ImageMatch is one scaled template match in logical desktop coordinates.
type ImageMatch struct {
	X      int32   `json:"x"`
	Y      int32   `json:"y"`
	Width  uint32  `json:"width"`
	Height uint32  `json:"height"`
	Score  float64 `json:"score"`
	Scale  float64 `json:"scale"`
}

// MatchDiagnostics reports action-specific template matching or wait work.
// Wait diagnostics use Attempts and ElapsedMs; matching diagnostics use the
// scale and candidate counters. Pointer fields preserve zero-valued counters.
type MatchDiagnostics struct {
	ScalesAttempted     uint32  `json:"scales_attempted"`
	CandidatesEvaluated uint64  `json:"candidates_evaluated"`
	Attempts            *uint64 `json:"attempts,omitempty"`
	ElapsedMs           *uint64 `json:"elapsed_ms,omitempty"`
}

// WindowBounds represents logical desktop window bounds.
type WindowBounds struct {
	X      int32  `json:"x"`
	Y      int32  `json:"y"`
	Width  uint32 `json:"width"`
	Height uint32 `json:"height"`
}
