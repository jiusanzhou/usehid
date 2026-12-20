//! Composable, read-only conditions shared by waiting and action verification.

use crate::agent::WaitDiagnostics;
use crate::agent_wire::{PreparedFindImage, WaitOptions};
use crate::error::{Error, Result};
use crate::target::{ElementSearch, ElementTarget};
use serde::Deserialize;
use std::time::Duration;

const MAX_CONDITION_DEPTH: usize = 4;
const MAX_CONDITION_NODES: usize = 16;

#[derive(Debug)]
pub(crate) enum Probe<T> {
    Pending,
    Ready(T),
}

#[derive(Debug)]
pub(crate) struct PollOutcome<T> {
    pub value: Option<T>,
    pub diagnostics: WaitDiagnostics,
}

/// The single polling scheduler used by legacy waits and new conditions.
pub(crate) fn poll_until<T, P, C, S, E>(
    options: WaitOptions,
    mut probe: P,
    mut now: C,
    mut sleep: S,
) -> std::result::Result<PollOutcome<T>, E>
where
    P: FnMut() -> std::result::Result<Probe<T>, E>,
    C: FnMut() -> Duration,
    S: FnMut(Duration) -> std::result::Result<(), E>,
{
    let start = now();
    let mut attempts = 0_u64;
    loop {
        attempts += 1;
        if let Probe::Ready(value) = probe()? {
            return Ok(PollOutcome {
                value: Some(value),
                diagnostics: WaitDiagnostics {
                    attempts,
                    elapsed_ms: now().saturating_sub(start).as_millis() as u64,
                },
            });
        }
        let elapsed = now().saturating_sub(start);
        if elapsed >= options.timeout {
            return Ok(PollOutcome {
                value: None,
                diagnostics: WaitDiagnostics {
                    attempts,
                    elapsed_ms: elapsed.as_millis() as u64,
                },
            });
        }
        sleep(options.poll_interval.min(options.timeout - elapsed))?;
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WindowCondition {
    pub id: String,
    #[serde(default = "default_true")]
    pub exists: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub bounds: Option<crate::engine::WindowBounds>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ElementCondition {
    pub target: ElementTarget,
    #[serde(default = "default_true")]
    pub exists: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImageCondition {
    pub template: String,
    #[serde(default)]
    pub threshold: Option<f64>,
    #[serde(default)]
    pub region: Option<crate::agent_wire::ImageRegion>,
    #[serde(default)]
    pub display: Option<String>,
    #[serde(default)]
    pub scales: Option<Vec<f64>>,
    #[serde(default)]
    pub mask: Option<String>,
    #[serde(default)]
    pub max_matches: Option<usize>,
    #[serde(default)]
    pub nms_threshold: Option<f64>,
    #[serde(default = "default_true")]
    pub exists: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CursorCondition {
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum WireCondition {
    Window(WindowCondition),
    Element(ElementCondition),
    Image(ImageCondition),
    Cursor(CursorCondition),
    All(Vec<WireCondition>),
    Any(Vec<WireCondition>),
    Not(Box<WireCondition>),
}

impl WireCondition {
    pub(crate) fn validate(&self) -> Result<()> {
        let mut nodes = 0;
        self.validate_at(1, &mut nodes)
    }

    fn validate_at(&self, depth: usize, nodes: &mut usize) -> Result<()> {
        *nodes += 1;
        if depth > MAX_CONDITION_DEPTH || *nodes > MAX_CONDITION_NODES {
            return Err(Error::InvalidAction(format!(
                "Condition must have at most {MAX_CONDITION_DEPTH} levels and {MAX_CONDITION_NODES} nodes"
            )));
        }
        match self {
            Self::Window(window) => validate_window(window),
            Self::Element(element) => element.target.validate(),
            Self::Image(_) => {
                // Image parsing and match-option validation happen during preparation.
                Ok(())
            }
            Self::Cursor(cursor) => {
                if cursor.x.is_none() && cursor.y.is_none() {
                    return Err(Error::InvalidAction(
                        "Cursor condition requires at least one of 'x' or 'y'".into(),
                    ));
                }
                Ok(())
            }
            Self::All(children) | Self::Any(children) => {
                if children.is_empty() {
                    return Err(Error::InvalidAction(
                        "Condition 'all' and 'any' must contain at least one child".into(),
                    ));
                }
                for child in children {
                    child.validate_at(depth + 1, nodes)?;
                }
                Ok(())
            }
            Self::Not(child) => child.validate_at(depth + 1, nodes),
        }
    }
}

#[derive(Debug)]
pub(crate) enum Condition {
    Window(WindowCondition),
    Element(ElementCondition),
    Image {
        image: PreparedFindImage,
        exists: bool,
    },
    Cursor(CursorCondition),
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
}

impl Condition {
    pub(crate) fn from_wire(condition: WireCondition) -> Result<Self> {
        condition.validate()?;
        Self::prepare(condition)
    }

    fn prepare(condition: WireCondition) -> Result<Self> {
        Ok(match condition {
            WireCondition::Window(window) => Self::Window(window),
            WireCondition::Element(element) => Self::Element(element),
            WireCondition::Image(image) => {
                let (image, exists) = crate::agent_wire::prepare_condition_image(image)?;
                Self::Image { image, exists }
            }
            WireCondition::Cursor(cursor) => Self::Cursor(cursor),
            WireCondition::All(children) => Self::All(
                children
                    .into_iter()
                    .map(Self::prepare)
                    .collect::<Result<Vec<_>>>()?,
            ),
            WireCondition::Any(children) => Self::Any(
                children
                    .into_iter()
                    .map(Self::prepare)
                    .collect::<Result<Vec<_>>>()?,
            ),
            WireCondition::Not(child) => Self::Not(Box::new(Self::prepare(*child)?)),
        })
    }

    pub(crate) fn required_capabilities(&self, capabilities: &mut Vec<&'static str>) {
        match self {
            Self::Window(_) => push_capability(capabilities, "window_read"),
            Self::Element(_) => {
                push_capability(capabilities, "accessibility");
                push_capability(capabilities, "element_target");
            }
            Self::Image { image, .. } => {
                push_capability(capabilities, "capture");
                if image.display.is_some() {
                    push_capability(capabilities, "displays");
                }
            }
            Self::Cursor(_) => push_capability(capabilities, "cursor"),
            Self::All(children) | Self::Any(children) => {
                for child in children {
                    child.required_capabilities(capabilities);
                }
            }
            Self::Not(child) => child.required_capabilities(capabilities),
        }
    }

    fn evaluate(&self, provider: &mut impl ConditionProvider) -> Result<ConditionMatch> {
        match self {
            Self::Window(expected) => {
                let windows = provider.windows()?;
                let found = windows.iter().any(|window| {
                    window.id == expected.id
                        && (expected
                            .title
                            .as_deref()
                            .is_none_or(|title| window.title == title))
                        && (expected.app.as_deref().is_none_or(|app| window.app == app))
                        && (expected.bounds.is_none_or(|bounds| {
                            window.bounds == crate::geometry::LogicalRect::from(bounds)
                        }))
                });
                Ok(existence(found, expected.exists))
            }
            Self::Element(expected) => {
                let search = match provider.element(&expected.target) {
                    // Renderer navigation can invalidate the previous AX/UIA
                    // subtree. The next poll re-resolves from the native window;
                    // indeterminate must not make `exists:false` or `not` true.
                    Err(Error::TargetStale(_)) => return Ok(ConditionMatch::Indeterminate),
                    other => other?,
                };
                Ok(if !search.matches.is_empty() {
                    existence(true, expected.exists)
                } else if search.truncated {
                    ConditionMatch::Indeterminate
                } else {
                    existence(false, expected.exists)
                })
            }
            Self::Image { image, exists } => Ok(existence(provider.image(image)?, *exists)),
            Self::Cursor(expected) => {
                let cursor = provider.cursor()?;
                let matches = expected.x.is_none_or(|x| cursor.x == x)
                    && expected.y.is_none_or(|y| cursor.y == y);
                Ok(if matches {
                    ConditionMatch::Match
                } else {
                    ConditionMatch::NoMatch
                })
            }
            Self::All(children) => {
                let mut indeterminate = false;
                for child in children {
                    match child.evaluate(provider)? {
                        ConditionMatch::Match => {}
                        ConditionMatch::NoMatch => return Ok(ConditionMatch::NoMatch),
                        ConditionMatch::Indeterminate => indeterminate = true,
                    }
                }
                Ok(if indeterminate {
                    ConditionMatch::Indeterminate
                } else {
                    ConditionMatch::Match
                })
            }
            Self::Any(children) => {
                let mut indeterminate = false;
                for child in children {
                    match child.evaluate(provider)? {
                        ConditionMatch::Match => return Ok(ConditionMatch::Match),
                        ConditionMatch::NoMatch => {}
                        ConditionMatch::Indeterminate => indeterminate = true,
                    }
                }
                Ok(if indeterminate {
                    ConditionMatch::Indeterminate
                } else {
                    ConditionMatch::NoMatch
                })
            }
            Self::Not(child) => Ok(match child.evaluate(provider)? {
                ConditionMatch::Match => ConditionMatch::NoMatch,
                ConditionMatch::NoMatch => ConditionMatch::Match,
                ConditionMatch::Indeterminate => ConditionMatch::Indeterminate,
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConditionMatch {
    Match,
    NoMatch,
    Indeterminate,
}

fn existence(found: bool, expected: bool) -> ConditionMatch {
    if found == expected {
        ConditionMatch::Match
    } else {
        ConditionMatch::NoMatch
    }
}

fn validate_window(window: &WindowCondition) -> Result<()> {
    if window.id.is_empty() {
        return Err(Error::InvalidAction(
            "Condition window ID cannot be empty".into(),
        ));
    }
    if !window.exists && (window.title.is_some() || window.app.is_some() || window.bounds.is_some())
    {
        return Err(Error::InvalidAction(
            "Window attributes cannot be tested when exists is false".into(),
        ));
    }
    Ok(())
}

fn default_true() -> bool {
    true
}

fn push_capability(capabilities: &mut Vec<&'static str>, capability: &'static str) {
    if !capabilities.contains(&capability) {
        capabilities.push(capability);
    }
}

pub(crate) trait ConditionProvider {
    fn windows(&mut self) -> Result<Vec<crate::window::WindowInfo>>;
    fn element(&mut self, target: &ElementTarget) -> Result<ElementSearch>;
    fn image(&mut self, image: &PreparedFindImage) -> Result<bool>;
    fn cursor(&mut self) -> Result<crate::screen::Position>;
}

pub(crate) struct NativeConditionProvider;

impl ConditionProvider for NativeConditionProvider {
    fn windows(&mut self) -> Result<Vec<crate::window::WindowInfo>> {
        crate::window::list_windows()
    }

    fn element(&mut self, target: &ElementTarget) -> Result<ElementSearch> {
        crate::target::resolve_element(&mut crate::target::NativeElementTargetProvider, target)
    }

    fn image(&mut self, image: &PreparedFindImage) -> Result<bool> {
        let capture = match image.region {
            Some(region) => {
                crate::screenshot::capture_region(region.x, region.y, region.width, region.height)
            }
            None => crate::screenshot::capture(image.display.as_deref()),
        }?;
        Ok(
            !crate::target::search_image_capture(&capture, &image.template, &image.options)?
                .matches
                .is_empty(),
        )
    }

    fn cursor(&mut self) -> Result<crate::screen::Position> {
        crate::screen::position()
    }
}

pub(crate) fn poll_condition<P, C, S>(
    condition: &Condition,
    options: WaitOptions,
    provider: &mut P,
    now: C,
    sleep: S,
) -> Result<PollOutcome<()>>
where
    P: ConditionProvider,
    C: FnMut() -> Duration,
    S: FnMut(Duration) -> Result<()>,
{
    poll_until(
        options,
        || {
            Ok(match condition.evaluate(provider)? {
                ConditionMatch::Match => Probe::Ready(()),
                ConditionMatch::NoMatch | ConditionMatch::Indeterminate => Probe::Pending,
            })
        },
        now,
        sleep,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::LogicalRect;
    use serde_json::json;
    use std::cell::Cell;
    use std::collections::VecDeque;

    fn semantic_target() -> ElementTarget {
        ElementTarget {
            window_id: "42".into(),
            role: Some("button".into()),
            native_role: None,
            name: Some("Run".into()),
            value: None,
            description: None,
            depth: Some(3),
            max_elements: Some(200),
        }
    }

    fn element_condition(exists: bool) -> Condition {
        Condition::from_wire(WireCondition::Element(ElementCondition {
            target: semantic_target(),
            exists,
        }))
        .unwrap()
    }

    fn window_condition() -> Condition {
        Condition::from_wire(
            serde_json::from_value(json!({
                "window": {"id": "42", "title": "Fixture"}
            }))
            .unwrap(),
        )
        .unwrap()
    }

    fn test_element(name: &str) -> crate::accessibility::UIElement {
        crate::accessibility::UIElement {
            role: "AXButton".into(),
            native_role: Some("AXButton".into()),
            window_id: Some("42".into()),
            title: Some(name.into()),
            value: None,
            description: None,
            enabled: Some(true),
            focused: None,
            bounds: None,
            children: Vec::new(),
            actions: None,
        }
    }

    #[derive(Default)]
    struct FakeProvider {
        windows: VecDeque<Result<Vec<crate::window::WindowInfo>>>,
        elements: VecDeque<Result<ElementSearch>>,
        images: VecDeque<Result<bool>>,
        cursors: VecDeque<Result<crate::screen::Position>>,
    }

    impl ConditionProvider for FakeProvider {
        fn windows(&mut self) -> Result<Vec<crate::window::WindowInfo>> {
            self.windows.pop_front().expect("unexpected window probe")
        }

        fn element(&mut self, _target: &ElementTarget) -> Result<ElementSearch> {
            self.elements.pop_front().expect("unexpected element probe")
        }

        fn image(&mut self, _image: &PreparedFindImage) -> Result<bool> {
            self.images.pop_front().expect("unexpected image probe")
        }

        fn cursor(&mut self) -> Result<crate::screen::Position> {
            self.cursors.pop_front().expect("unexpected cursor probe")
        }
    }

    fn search(matches: Vec<crate::accessibility::UIElement>, truncated: bool) -> ElementSearch {
        ElementSearch { matches, truncated }
    }

    fn evaluate_element(condition: &Condition, result: ElementSearch) -> ConditionMatch {
        condition
            .evaluate(&mut FakeProvider {
                elements: VecDeque::from([Ok(result)]),
                ..FakeProvider::default()
            })
            .unwrap()
    }

    #[test]
    fn validation_enforces_strict_bounded_composition() {
        assert!(WireCondition::All(Vec::new()).validate().is_err());
        assert!(serde_json::from_value::<WireCondition>(json!({
            "cursor": {"unknown": true}
        }))
        .is_err());
        assert!(
            Condition::from_wire(serde_json::from_value(json!({"cursor": {}})).unwrap()).is_err()
        );

        let leaf = || serde_json::from_value::<WireCondition>(json!({"cursor": {"x": 0}})).unwrap();
        let deep = WireCondition::Not(Box::new(WireCondition::Not(Box::new(WireCondition::Not(
            Box::new(WireCondition::Not(Box::new(leaf()))),
        )))));
        assert!(deep.validate().is_err());
        assert!(WireCondition::All((0..17).map(|_| leaf()).collect())
            .validate()
            .is_err());
    }

    #[test]
    fn existential_elements_handle_duplicates_absence_and_truncation() {
        let present = search(vec![test_element("Run"), test_element("Run")], false);
        assert_eq!(
            evaluate_element(&element_condition(true), present),
            ConditionMatch::Match
        );
        let present = search(vec![test_element("Run"), test_element("Run")], false);
        assert_eq!(
            evaluate_element(&element_condition(false), present),
            ConditionMatch::NoMatch
        );
        assert_eq!(
            evaluate_element(&element_condition(false), search(Vec::new(), false)),
            ConditionMatch::Match
        );
        assert_eq!(
            evaluate_element(&element_condition(false), search(Vec::new(), true)),
            ConditionMatch::Indeterminate
        );
    }

    #[test]
    fn three_valued_combinators_never_turn_indeterminate_into_truth() {
        let unknown = Condition::Not(Box::new(Condition::Not(Box::new(element_condition(false)))));
        assert_eq!(
            unknown
                .evaluate(&mut FakeProvider {
                    elements: VecDeque::from([Ok(search(Vec::new(), true))]),
                    ..FakeProvider::default()
                })
                .unwrap(),
            ConditionMatch::Indeterminate
        );
        assert_eq!(
            Condition::All(vec![element_condition(true), element_condition(false)])
                .evaluate(&mut FakeProvider {
                    elements: VecDeque::from([
                        Ok(search(Vec::new(), true)),
                        Ok(search(Vec::new(), false)),
                    ]),
                    ..FakeProvider::default()
                })
                .unwrap(),
            ConditionMatch::Indeterminate
        );
        assert_eq!(
            Condition::Any(vec![element_condition(true), element_condition(false)])
                .evaluate(&mut FakeProvider {
                    elements: VecDeque::from([
                        Ok(search(Vec::new(), false)),
                        Ok(search(Vec::new(), true)),
                    ]),
                    ..FakeProvider::default()
                })
                .unwrap(),
            ConditionMatch::Indeterminate
        );
    }

    #[test]
    fn window_and_cursor_leaves_use_exact_values() {
        let window = crate::window::WindowInfo {
            id: "42".into(),
            title: "Fixture".into(),
            app: "Test".into(),
            bounds: LogicalRect {
                x: 0,
                y: 0,
                width: 100,
                height: 80,
            },
            display_id: None,
        };
        assert_eq!(
            window_condition()
                .evaluate(&mut FakeProvider {
                    windows: VecDeque::from([Ok(vec![window])]),
                    ..FakeProvider::default()
                })
                .unwrap(),
            ConditionMatch::Match
        );
        let cursor = Condition::from_wire(
            serde_json::from_value(json!({
                "cursor": {"x": 10, "y": 20}
            }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            cursor
                .evaluate(&mut FakeProvider {
                    cursors: VecDeque::from([Ok(crate::screen::Position { x: 10, y: 20 })]),
                    ..FakeProvider::default()
                })
                .unwrap(),
            ConditionMatch::Match
        );
    }

    #[test]
    fn condition_polling_propagates_backend_errors_without_retrying() {
        let cursor =
            Condition::from_wire(serde_json::from_value(json!({"cursor": {"x": 10}})).unwrap())
                .unwrap();
        let sleeps = Cell::new(0);
        let result = poll_condition(
            &cursor,
            WaitOptions {
                timeout: Duration::from_millis(5_000),
                poll_interval: Duration::from_millis(100),
                diagnostics: true,
            },
            &mut FakeProvider {
                cursors: VecDeque::from([Err(Error::PermissionDenied(
                    "cursor access denied".into(),
                ))]),
                ..FakeProvider::default()
            },
            || Duration::ZERO,
            |_| {
                sleeps.set(sleeps.get() + 1);
                Ok(())
            },
        );
        assert!(matches!(result, Err(Error::PermissionDenied(_))));
        assert_eq!(sleeps.get(), 0);
    }

    #[test]
    fn condition_polling_reresolves_after_stale_element_without_negating_it() {
        let condition = element_condition(false);
        let outcome = poll_condition(
            &condition,
            WaitOptions {
                timeout: Duration::from_millis(100),
                poll_interval: Duration::from_millis(20),
                diagnostics: false,
            },
            &mut FakeProvider {
                elements: VecDeque::from([
                    Err(Error::TargetStale("renderer navigating".into())),
                    Ok(search(Vec::new(), false)),
                ]),
                ..FakeProvider::default()
            },
            || Duration::ZERO,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(outcome.value, Some(()));
        assert_eq!(outcome.diagnostics.attempts, 2);
    }

    #[test]
    fn condition_polling_propagates_cancellation() {
        let cursor =
            Condition::from_wire(serde_json::from_value(json!({"cursor": {"x": 10}})).unwrap())
                .unwrap();
        let result = poll_condition(
            &cursor,
            WaitOptions {
                timeout: Duration::from_millis(5_000),
                poll_interval: Duration::from_millis(100),
                diagnostics: true,
            },
            &mut FakeProvider {
                cursors: VecDeque::from([Ok(crate::screen::Position { x: 0, y: 0 })]),
                ..FakeProvider::default()
            },
            || Duration::ZERO,
            |_| Err(Error::Cancelled("cancelled".into())),
        );
        assert!(matches!(result, Err(Error::Cancelled(_))));
    }

    #[test]
    fn condition_polling_retries_pending_and_stops_on_match() {
        let cursor = Condition::from_wire(
            serde_json::from_value(json!({
                "cursor": {"x": 10}
            }))
            .unwrap(),
        )
        .unwrap();
        let now = Cell::new(Duration::ZERO);
        let mut sleeps = Vec::new();
        let outcome = poll_condition(
            &cursor,
            WaitOptions {
                timeout: Duration::from_millis(50),
                poll_interval: Duration::from_millis(100),
                diagnostics: true,
            },
            &mut FakeProvider {
                cursors: VecDeque::from([
                    Ok(crate::screen::Position { x: 0, y: 0 }),
                    Ok(crate::screen::Position { x: 10, y: 0 }),
                ]),
                ..FakeProvider::default()
            },
            || now.get(),
            |duration| {
                sleeps.push(duration);
                now.set(now.get() + duration);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(outcome.value, Some(()));
        assert_eq!(outcome.diagnostics.attempts, 2);
        assert_eq!(sleeps, vec![Duration::from_millis(50)]);
    }
}
