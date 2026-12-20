//! Strict, fresh semantic target resolution shared by waits and mutations.
//!
//! Targets contain selectors, never native element handles. Native backends
//! rebuild the bounded window subtree for every resolution.

// Unit tests exercise this module now; conditions and targeted input consume it next.
#![allow(dead_code)]

use crate::accessibility::{Bounds, UIElement};
use crate::error::{Error, Result};
use crate::geometry::{Capture, CaptureMetadata, DisplayInfo};
use crate::screen::Position;
use crate::template::{GrayImage, LogicalScaledTemplateMatch, MatchDiagnostics, MatchOptions};
use serde::{Deserialize, Serialize};

pub(crate) const DEFAULT_TARGET_DEPTH: u32 = 3;
pub(crate) const DEFAULT_TARGET_MAX_ELEMENTS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ElementTarget {
    pub window_id: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub native_role: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub depth: Option<u32>,
    #[serde(default)]
    pub max_elements: Option<usize>,
}

impl ElementTarget {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.window_id.is_empty() {
            return Err(Error::InvalidAction(
                "Target window_id cannot be empty".into(),
            ));
        }
        if self.role.is_none()
            && self.native_role.is_none()
            && self.name.is_none()
            && self.value.is_none()
            && self.description.is_none()
        {
            return Err(Error::InvalidAction(
                "Element target requires at least one selector besides window_id".into(),
            ));
        }
        if self.role.as_deref().is_some_and(str::is_empty)
            || self.native_role.as_deref().is_some_and(str::is_empty)
        {
            return Err(Error::InvalidAction(
                "Element role and native_role cannot be empty".into(),
            ));
        }
        if let Some(role) = self.role.as_deref() {
            canonical_role(role)?;
        }
        let depth = self.depth.unwrap_or(DEFAULT_TARGET_DEPTH);
        let max_elements = self.max_elements.unwrap_or(DEFAULT_TARGET_MAX_ELEMENTS);
        if !(1..=8).contains(&depth) {
            return Err(Error::InvalidAction(
                "Element target depth must be between 1 and 8".into(),
            ));
        }
        if !(1..=1000).contains(&max_elements) {
            return Err(Error::InvalidAction(
                "Element target max_elements must be between 1 and 1000".into(),
            ));
        }
        Ok(())
    }

    fn matches(&self, element: &UIElement) -> bool {
        let native_role = element.native_role.as_deref().unwrap_or(&element.role);
        self.role
            .as_deref()
            .is_none_or(|role| canonical_role(role).is_ok_and(|role| role.matches(native_role)))
            && self
                .native_role
                .as_deref()
                .is_none_or(|selector| native_role == selector)
            && exact_match(self.name.as_deref(), element.title.as_deref())
            && exact_match(self.value.as_deref(), element.value.as_deref())
            && exact_match(self.description.as_deref(), element.description.as_deref())
    }
}

fn exact_match(selector: Option<&str>, value: Option<&str>) -> bool {
    selector.is_none_or(|selector| value == Some(selector))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CanonicalRole {
    Button,
    TextField,
    Window,
}

impl CanonicalRole {
    fn matches(self, native_role: &str) -> bool {
        match self {
            Self::Button => matches!(native_role, "AXButton" | "Button"),
            Self::TextField => matches!(native_role, "AXTextField" | "AXTextArea" | "Edit"),
            Self::Window => matches!(native_role, "AXWindow" | "Window"),
        }
    }
}

fn canonical_role(role: &str) -> Result<CanonicalRole> {
    match role {
        "button" => Ok(CanonicalRole::Button),
        "text_field" => Ok(CanonicalRole::TextField),
        "window" => Ok(CanonicalRole::Window),
        _ => Err(Error::InvalidAction(format!(
            "Unknown canonical element role '{role}'; use native_role for platform-specific roles"
        ))),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ElementSearch {
    pub matches: Vec<UIElement>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Presence {
    Present,
    Absent,
    Indeterminate,
}

pub(crate) fn search_element_tree(
    root: &UIElement,
    target: &ElementTarget,
    truncated: bool,
) -> Result<ElementSearch> {
    target.validate()?;
    let mut matches = Vec::new();
    collect_matches(root, target, &mut matches);
    Ok(ElementSearch { matches, truncated })
}

fn collect_matches(element: &UIElement, target: &ElementTarget, matches: &mut Vec<UIElement>) {
    if target.matches(element) {
        let mut matched = element.clone();
        matched.children.clear();
        matches.push(matched);
    }
    for child in &element.children {
        collect_matches(child, target, matches);
    }
}

pub(crate) fn presence(search: &ElementSearch) -> Presence {
    if !search.matches.is_empty() {
        Presence::Present
    } else if search.truncated {
        Presence::Indeterminate
    } else {
        Presence::Absent
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedElement {
    pub element: UIElement,
    pub point: Position,
}

pub(crate) fn unique_element(
    search: ElementSearch,
    displays: &[DisplayInfo],
) -> Result<ResolvedElement> {
    if search.truncated {
        return Err(Error::InvalidAction(
            "Element target traversal was truncated before uniqueness could be established".into(),
        ));
    }
    if search.matches.is_empty() {
        return Err(Error::TargetNotFound(
            "No element matched the semantic target".into(),
        ));
    }

    let mut actionable = Vec::new();
    for element in &search.matches {
        if element.enabled == Some(false) {
            continue;
        }
        if let Some(bounds) = &element.bounds {
            actionable.push(ResolvedElement {
                element: element.clone(),
                point: checked_action_point(bounds, displays)?,
            });
        }
    }
    match actionable.len() {
        0 => Err(Error::InvalidAction(
            "Semantic target matched no enabled element with actionable bounds".into(),
        )),
        1 => Ok(actionable.remove(0)),
        _ => Err(Error::InvalidAction(
            "target_ambiguous: semantic target matched multiple actionable elements".into(),
        )),
    }
}

pub(crate) fn checked_action_point(bounds: &Bounds, displays: &[DisplayInfo]) -> Result<Position> {
    let values = [bounds.x, bounds.y, bounds.width, bounds.height];
    if values.iter().any(|value| !value.is_finite()) {
        return Err(Error::InvalidAction(
            "Element bounds must contain only finite numbers".into(),
        ));
    }
    if bounds.width <= 0.0 || bounds.height <= 0.0 {
        return Err(Error::InvalidAction(
            "Element bounds must have positive width and height".into(),
        ));
    }
    // Reject sub-pixel rectangles whose rounded action area would disappear.
    if bounds.width.round() < 1.0 || bounds.height.round() < 1.0 {
        return Err(Error::InvalidAction(
            "Element bounds round to an empty action area".into(),
        ));
    }
    // Check the far edge before converting either coordinate to an integer.
    let right = bounds.x + bounds.width;
    let bottom = bounds.y + bounds.height;
    if !right.is_finite() || !bottom.is_finite() {
        return Err(Error::InvalidAction(
            "Element bounds exceed the supported coordinate range".into(),
        ));
    }
    let x = checked_coordinate(bounds.x + bounds.width / 2.0, "x")?;
    let y = checked_coordinate(bounds.y + bounds.height / 2.0, "y")?;
    let point = Position { x, y };
    ensure_on_display(point, displays)?;
    Ok(point)
}

fn ensure_on_display(point: Position, displays: &[DisplayInfo]) -> Result<()> {
    if displays.iter().any(|display| {
        let x = i64::from(point.x);
        let y = i64::from(point.y);
        x >= i64::from(display.bounds.x)
            && x < display.bounds.right()
            && y >= i64::from(display.bounds.y)
            && y < display.bounds.bottom()
    }) {
        Ok(())
    } else {
        Err(Error::InvalidAction(
            "Action point is outside every current display".into(),
        ))
    }
}

fn checked_coordinate(value: f64, axis: &str) -> Result<i32> {
    let rounded = value.round();
    if !rounded.is_finite() || rounded < f64::from(i32::MIN) || rounded > f64::from(i32::MAX) {
        return Err(Error::InvalidAction(format!(
            "Element action-point {axis} is outside the supported coordinate range"
        )));
    }
    Ok(rounded as i32)
}

pub(crate) trait ElementTargetProvider {
    fn element_tree(
        &mut self,
        window_id: &str,
        depth: u32,
        max_elements: usize,
    ) -> Result<(UIElement, bool)>;

    fn displays(&mut self) -> Result<Vec<DisplayInfo>>;
}

pub(crate) struct NativeElementTargetProvider;

impl ElementTargetProvider for NativeElementTargetProvider {
    fn element_tree(
        &mut self,
        window_id: &str,
        depth: u32,
        max_elements: usize,
    ) -> Result<(UIElement, bool)> {
        crate::accessibility::get_ui_tree_for_target(window_id, depth, max_elements)
    }

    fn displays(&mut self) -> Result<Vec<DisplayInfo>> {
        crate::screen::displays()
    }
}

pub(crate) fn resolve_element<P: ElementTargetProvider + ?Sized>(
    provider: &mut P,
    target: &ElementTarget,
) -> Result<ElementSearch> {
    target.validate()?;
    let (tree, truncated) = provider.element_tree(
        &target.window_id,
        target.depth.unwrap_or(DEFAULT_TARGET_DEPTH),
        target.max_elements.unwrap_or(DEFAULT_TARGET_MAX_ELEMENTS),
    )?;
    search_element_tree(&tree, target, truncated)
}

pub(crate) fn resolve_unique_element<P: ElementTargetProvider + ?Sized>(
    provider: &mut P,
    target: &ElementTarget,
) -> Result<ResolvedElement> {
    let search = resolve_element(provider, target)?;
    let displays = provider.displays()?;
    unique_element(search, &displays)
}

#[derive(Debug)]
pub(crate) struct ImageSearch {
    pub matches: Vec<LogicalScaledTemplateMatch>,
    pub match_limit: usize,
    pub metadata: CaptureMetadata,
    pub diagnostics: MatchDiagnostics,
}

pub(crate) fn search_image_capture(
    capture: &Capture,
    template: &GrayImage,
    options: &MatchOptions,
) -> Result<ImageSearch> {
    let image = GrayImage::from_png(&capture.png)?;
    let metadata = &capture.metadata;
    if image.width() != metadata.pixel_width || image.height() != metadata.pixel_height {
        return Err(Error::ScreenshotFailed(
            "Capture metadata does not match decoded PNG dimensions".into(),
        ));
    }
    let outcome = crate::template::find_template_with_options(&image, template, options)?;
    let matches = outcome
        .matches
        .into_iter()
        .map(|matched| {
            matched.to_logical(
                &image,
                metadata.bounds.x,
                metadata.bounds.y,
                metadata.bounds.width,
                metadata.bounds.height,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(ImageSearch {
        matches,
        match_limit: options.max_matches,
        metadata: metadata.clone(),
        diagnostics: outcome.diagnostics,
    })
}

pub(crate) fn unique_image_match(
    search: ImageSearch,
    displays: &[DisplayInfo],
) -> Result<(Position, LogicalScaledTemplateMatch)> {
    if search.match_limit < 2 {
        return Err(Error::InvalidAction(
            "Image mutation targets require max_matches of at least 2 to detect ambiguity".into(),
        ));
    }
    if search.matches.len() != 1 {
        return if search.matches.is_empty() {
            Err(Error::TargetNotFound("No image matched the target".into()))
        } else {
            Err(Error::InvalidAction(
                "target_ambiguous: image target has multiple post-NMS matches".into(),
            ))
        };
    }
    let matched = search.matches.into_iter().next().unwrap();
    if matched.width == 0 || matched.height == 0 {
        return Err(Error::InvalidAction(
            "Image target match must have positive width and height".into(),
        ));
    }
    let x = i64::from(matched.x) + i64::from(matched.width / 2);
    let y = i64::from(matched.y) + i64::from(matched.height / 2);
    let point = Position {
        x: i32::try_from(x)
            .map_err(|_| Error::InvalidAction("Image action-point x overflow".into()))?,
        y: i32::try_from(y)
            .map_err(|_| Error::InvalidAction("Image action-point y overflow".into()))?,
    };
    ensure_on_display(point, displays)?;
    Ok((point, matched))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::LogicalRect;

    fn element(native_role: &str, name: &str, bounds: Option<Bounds>) -> UIElement {
        UIElement {
            role: native_role.into(),
            native_role: Some(native_role.into()),
            window_id: Some("42".into()),
            title: Some(name.into()),
            value: None,
            description: None,
            enabled: Some(true),
            focused: None,
            bounds,
            children: Vec::new(),
            actions: None,
        }
    }

    fn target(role: Option<&str>, name: Option<&str>) -> ElementTarget {
        ElementTarget {
            window_id: "42".into(),
            role: role.map(Into::into),
            native_role: None,
            name: name.map(Into::into),
            value: None,
            description: None,
            depth: Some(8),
            max_elements: Some(1000),
        }
    }

    fn displays() -> Vec<DisplayInfo> {
        vec![DisplayInfo {
            id: "left".into(),
            bounds: LogicalRect {
                x: -1920,
                y: -100,
                width: 3840,
                height: 1200,
            },
            primary: true,
        }]
    }

    #[test]
    fn validates_strict_selectors_and_budgets() {
        let mut value = target(None, None);
        assert!(value.validate().is_err());
        value.role = Some("unknown".into());
        assert!(value.validate().is_err());
        value.role = Some("button".into());
        value.depth = Some(0);
        assert!(value.validate().is_err());
        value.depth = Some(8);
        value.max_elements = Some(1001);
        assert!(value.validate().is_err());
        value.max_elements = Some(1000);
        assert!(value.validate().is_ok());
        assert!(serde_json::from_str::<ElementTarget>(
            r#"{"window_id":"42","role":"button","unknown":true}"#
        )
        .is_err());
        assert!(
            serde_json::from_str::<ElementTarget>(r#"{"window_id":"","role":"button"}"#)
                .unwrap()
                .validate()
                .is_err()
        );
    }

    #[test]
    fn selectors_are_exact_case_sensitive_and_conjunctive() {
        let root = element("AXTextField", "Search", None);
        let exact = target(Some("text_field"), Some("Search"));
        assert_eq!(
            presence(&search_element_tree(&root, &exact, false).unwrap()),
            Presence::Present
        );
        for wrong in ["search", "Sear", "Search "] {
            let target = target(Some("text_field"), Some(wrong));
            assert_eq!(
                presence(&search_element_tree(&root, &target, false).unwrap()),
                Presence::Absent
            );
        }
        let mut both = exact;
        both.native_role = Some("AXButton".into());
        assert_eq!(
            presence(&search_element_tree(&root, &both, false).unwrap()),
            Presence::Absent
        );
    }

    #[test]
    fn presence_distinguishes_absence_from_truncation() {
        let root = element("AXWindow", "root", None);
        let target = target(Some("button"), Some("Run"));
        let search = search_element_tree(&root, &target, false).unwrap();
        assert_eq!(presence(&search), Presence::Absent);
        let search = search_element_tree(&root, &target, true).unwrap();
        assert_eq!(presence(&search), Presence::Indeterminate);
        let root = UIElement {
            children: vec![element("AXButton", "Run", None)],
            ..element("AXWindow", "root", None)
        };
        let search = search_element_tree(&root, &target, true).unwrap();
        assert_eq!(presence(&search), Presence::Present);
    }

    #[test]
    fn mutation_requires_complete_unique_actionable_match() {
        let bounds = Some(Bounds {
            x: 10.0,
            y: 20.0,
            width: 30.0,
            height: 20.0,
        });
        let button = element("AXButton", "Run", bounds.clone());
        let target = target(Some("button"), Some("Run"));
        let search = search_element_tree(&button, &target, true).unwrap();
        assert!(unique_element(search, &displays()).is_err());
        let root = UIElement {
            children: vec![button.clone(), button],
            ..element("AXWindow", "root", None)
        };
        let search = search_element_tree(&root, &target, false).unwrap();
        assert!(unique_element(search, &displays())
            .unwrap_err()
            .to_string()
            .contains("target_ambiguous"));
        let search = search_element_tree(&button_for_test(bounds), &target, false).unwrap();
        let point = unique_element(search, &displays()).unwrap().point;
        assert_eq!((point.x, point.y), (25, 30));
    }

    struct FakeProvider {
        tree: UIElement,
        truncated: bool,
        calls: usize,
    }

    impl ElementTargetProvider for FakeProvider {
        fn element_tree(
            &mut self,
            window_id: &str,
            _depth: u32,
            _max_elements: usize,
        ) -> Result<(UIElement, bool)> {
            assert_eq!(window_id, "42");
            self.calls += 1;
            Ok((self.tree.clone(), self.truncated))
        }

        fn displays(&mut self) -> Result<Vec<DisplayInfo>> {
            Ok(displays())
        }
    }

    #[test]
    fn native_provider_contract_reresolves_rename_and_move() {
        let bounds = Some(Bounds {
            x: 10.0,
            y: 20.0,
            width: 30.0,
            height: 20.0,
        });
        let mut provider = FakeProvider {
            tree: element("AXButton", "Run", bounds),
            truncated: false,
            calls: 0,
        };
        let target = target(Some("button"), Some("Run"));
        let resolved = resolve_unique_element(&mut provider, &target).unwrap();
        assert_eq!(resolved.element.enabled, Some(true));
        assert_eq!((resolved.point.x, resolved.point.y), (25, 30));

        provider.tree.title = Some("Other".into());
        assert!(matches!(
            resolve_unique_element(&mut provider, &target),
            Err(Error::TargetNotFound(_))
        ));

        provider.tree.title = Some("Run".into());
        provider.tree.bounds = Some(Bounds {
            x: 100.0,
            y: 200.0,
            width: 30.0,
            height: 20.0,
        });
        let moved = resolve_unique_element(&mut provider, &target).unwrap();
        assert_eq!((moved.point.x, moved.point.y), (115, 210));
        assert_eq!(provider.calls, 3);
    }

    fn button_for_test(bounds: Option<Bounds>) -> UIElement {
        element("AXButton", "Run", bounds)
    }

    #[test]
    fn disabled_elements_exist_but_are_not_actionable() {
        let mut button = element(
            "AXButton",
            "Run",
            Some(Bounds {
                x: 0.0,
                y: 0.0,
                width: 20.0,
                height: 20.0,
            }),
        );
        button.enabled = Some(false);
        let target = target(Some("button"), Some("Run"));
        let search = search_element_tree(&button, &target, false).unwrap();
        assert_eq!(presence(&search), Presence::Present);
        assert!(unique_element(search, &displays()).is_err());
    }

    #[test]
    fn checked_action_point_rejects_invalid_geometry_and_supports_negative_origins() {
        let valid = Bounds {
            x: -100.0,
            y: -50.0,
            width: 30.0,
            height: 20.0,
        };
        let point = checked_action_point(&valid, &displays()).unwrap();
        assert_eq!((point.x, point.y), (-85, -40));
        for invalid in [
            Bounds {
                x: f64::NAN,
                ..valid
            },
            Bounds {
                x: f64::INFINITY,
                ..valid
            },
            Bounds {
                width: 0.0,
                ..valid
            },
            Bounds {
                height: -1.0,
                ..valid
            },
            Bounds {
                width: 0.2,
                ..valid
            },
            Bounds {
                x: f64::MAX,
                ..valid
            },
        ] {
            assert!(checked_action_point(&invalid, &displays()).is_err());
        }
        assert!(checked_action_point(
            &Bounds {
                x: 10_000.0,
                ..valid
            },
            &displays()
        )
        .is_err());
    }

    fn image_capture(pixels: &[u8]) -> Capture {
        let mut encoded = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut encoded, pixels.len() as u32, 1);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(pixels).unwrap();
        }
        Capture {
            png: encoded,
            metadata: CaptureMetadata {
                display_id: None,
                bounds: LogicalRect {
                    x: -100,
                    y: 50,
                    width: pixels.len() as u32,
                    height: 1,
                },
                pixel_width: pixels.len() as u32,
                pixel_height: 1,
            },
        }
    }

    #[test]
    fn image_resolution_rejects_multiple_post_nms_matches() {
        let template = GrayImage::from_grayscale(1, 1, vec![1]).unwrap();
        let options = MatchOptions {
            max_matches: 2,
            ..MatchOptions::default()
        };
        let ambiguous =
            search_image_capture(&image_capture(&[1, 0, 1, 0]), &template, &options).unwrap();
        assert_eq!(ambiguous.matches.len(), 2);
        assert!(unique_image_match(ambiguous, &displays())
            .unwrap_err()
            .to_string()
            .contains("target_ambiguous"));

        let single = search_image_capture(&image_capture(&[1, 0]), &template, &options).unwrap();
        let (point, _) = unique_image_match(single, &displays()).unwrap();
        assert_eq!((point.x, point.y), (-100, 50));

        let absent = search_image_capture(&image_capture(&[0, 0]), &template, &options).unwrap();
        assert!(matches!(
            unique_image_match(absent, &displays()),
            Err(Error::TargetNotFound(_))
        ));
    }

    #[test]
    fn image_mutations_require_ambiguity_budget_and_valid_display_geometry() {
        let template = GrayImage::from_grayscale(1, 1, vec![1]).unwrap();
        let single =
            search_image_capture(&image_capture(&[1, 0]), &template, &MatchOptions::default())
                .unwrap();
        assert!(unique_image_match(single, &displays())
            .unwrap_err()
            .to_string()
            .contains("max_matches"));

        let options = MatchOptions {
            max_matches: 2,
            ..MatchOptions::default()
        };
        let mut zero_sized =
            search_image_capture(&image_capture(&[1, 0]), &template, &options).unwrap();
        zero_sized.matches[0].width = 0;
        assert!(unique_image_match(zero_sized, &displays())
            .unwrap_err()
            .to_string()
            .contains("positive width and height"));

        let mut off_display_capture = image_capture(&[1, 0]);
        off_display_capture.metadata.bounds.x = 10_000;
        let off_display = search_image_capture(&off_display_capture, &template, &options).unwrap();
        assert!(unique_image_match(off_display, &displays())
            .unwrap_err()
            .to_string()
            .contains("outside every current display"));
    }

    #[test]
    fn image_resolution_rejects_inconsistent_capture_metadata() {
        let template = GrayImage::from_grayscale(1, 1, vec![1]).unwrap();
        let mut capture = image_capture(&[1, 0]);
        capture.metadata.pixel_width = 3;
        assert!(search_image_capture(&capture, &template, &MatchOptions::default()).is_err());
    }
}
