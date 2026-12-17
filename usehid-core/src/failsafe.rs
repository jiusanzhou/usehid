//! Failsafe mechanism for emergency stop
//!
//! Provides safety features to prevent runaway automation.

use crate::geometry::LogicalRect;
use crate::screen::{Position, ScreenSize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Global failsafe state
static FAILSAFE_ENABLED: AtomicBool = AtomicBool::new(true);
static FAILSAFE_TRIGGERED: Mutex<Option<FailsafeError>> = Mutex::new(None);
static FAILSAFE_DWELL: Mutex<DwellTracker> = Mutex::new(DwellTracker::new());

/// Corner positions for failsafe trigger
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailsafeCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Failsafe configuration
#[derive(Debug, Clone)]
pub struct FailsafeConfig {
    /// Enable failsafe (default: true)
    pub enabled: bool,
    /// Corner detection threshold in pixels (default: 5)
    pub corner_threshold: i32,
    /// Corners that trigger failsafe (default: all corners)
    pub trigger_corners: Vec<FailsafeCorner>,
    /// Minimum time mouse must be in corner to trigger (ms, default: 0 = immediate)
    pub dwell_time_ms: u64,
}

impl Default for FailsafeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            corner_threshold: 5,
            trigger_corners: vec![
                FailsafeCorner::TopLeft,
                FailsafeCorner::TopRight,
                FailsafeCorner::BottomLeft,
                FailsafeCorner::BottomRight,
            ],
            dwell_time_ms: 0,
        }
    }
}

/// Failsafe error
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailsafeError {
    pub corner: FailsafeCorner,
    pub position: (i32, i32),
}

impl std::fmt::Display for FailsafeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Failsafe triggered: mouse moved to {:?} corner at ({}, {})",
            self.corner, self.position.0, self.position.1
        )
    }
}

impl std::error::Error for FailsafeError {}

#[derive(Default)]
struct DwellTracker {
    candidate: Option<(FailsafeCorner, Instant)>,
}

impl DwellTracker {
    const fn new() -> Self {
        Self { candidate: None }
    }

    fn reset(&mut self) {
        self.candidate = None;
    }

    fn check(
        &mut self,
        config: &FailsafeConfig,
        position: Position,
        size: ScreenSize,
        now: Instant,
    ) -> Option<FailsafeError> {
        self.check_bounds(config, position, legacy_bounds(size), now)
    }

    fn check_bounds(
        &mut self,
        config: &FailsafeConfig,
        position: Position,
        bounds: LogicalRect,
        now: Instant,
    ) -> Option<FailsafeError> {
        let Some(corner) = detect_corner_in_bounds(position, bounds, config) else {
            self.reset();
            return None;
        };
        let error = || FailsafeError {
            corner,
            position: (position.x, position.y),
        };
        let dwell = Duration::from_millis(config.dwell_time_ms);
        if dwell.is_zero() {
            self.reset();
            return Some(error());
        }

        match self.candidate {
            Some((candidate, started)) if candidate == corner => {
                if now.saturating_duration_since(started) >= dwell {
                    self.reset();
                    Some(error())
                } else {
                    None
                }
            }
            _ => {
                self.candidate = Some((corner, now));
                None
            }
        }
    }
}

fn lock_state<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn legacy_bounds(size: ScreenSize) -> LogicalRect {
    LogicalRect {
        x: 0,
        y: 0,
        width: size.width,
        height: size.height,
    }
}

fn detect_corner_in_bounds(
    position: Position,
    bounds: LogicalRect,
    config: &FailsafeConfig,
) -> Option<FailsafeCorner> {
    if bounds.width == 0 || bounds.height == 0 {
        return None;
    }

    let x = i64::from(position.x);
    let y = i64::from(position.y);
    let left = i64::from(bounds.x);
    let top = i64::from(bounds.y);
    let right = bounds.right() - 1;
    let bottom = bounds.bottom() - 1;
    let threshold = i64::from(config.corner_threshold.max(0));
    config
        .trigger_corners
        .iter()
        .copied()
        .find(|corner| match corner {
            FailsafeCorner::TopLeft => x <= left + threshold && y <= top + threshold,
            FailsafeCorner::TopRight => x >= right - threshold && y <= top + threshold,
            FailsafeCorner::BottomLeft => x <= left + threshold && y >= bottom - threshold,
            FailsafeCorner::BottomRight => x >= right - threshold && y >= bottom - threshold,
        })
}

#[cfg(test)]
fn detect_corner(
    position: Position,
    size: ScreenSize,
    config: &FailsafeConfig,
) -> Option<FailsafeCorner> {
    detect_corner_in_bounds(position, legacy_bounds(size), config)
}

/// Enable or disable the global failsafe
pub fn set_failsafe_enabled(enabled: bool) {
    FAILSAFE_ENABLED.store(enabled, Ordering::SeqCst);
    if !enabled {
        lock_state(&FAILSAFE_DWELL).reset();
    }
}

/// Check if failsafe is enabled
pub fn is_failsafe_enabled() -> bool {
    FAILSAFE_ENABLED.load(Ordering::SeqCst)
}

/// Check if failsafe has been triggered
pub fn is_failsafe_triggered() -> bool {
    lock_state(&FAILSAFE_TRIGGERED).is_some()
}

/// Reset the failsafe triggered state
pub fn reset_failsafe() {
    *lock_state(&FAILSAFE_TRIGGERED) = None;
    lock_state(&FAILSAFE_DWELL).reset();
}

fn check_position(
    config: &FailsafeConfig,
    position: Position,
    size: ScreenSize,
    now: Instant,
) -> Result<(), FailsafeError> {
    if !config.enabled || !is_failsafe_enabled() {
        lock_state(&FAILSAFE_DWELL).reset();
        return Ok(());
    }

    if let Some(error) = lock_state(&FAILSAFE_TRIGGERED).clone() {
        return Err(error);
    }

    let error = lock_state(&FAILSAFE_DWELL).check(config, position, size, now);
    if let Some(error) = error {
        *lock_state(&FAILSAFE_TRIGGERED) = Some(error.clone());
        return Err(error);
    }
    Ok(())
}

/// Check if current mouse position triggers failsafe
pub fn check_failsafe(config: &FailsafeConfig) -> Result<(), FailsafeError> {
    if !config.enabled || !is_failsafe_enabled() {
        lock_state(&FAILSAFE_DWELL).reset();
        return Ok(());
    }

    if let Some(error) = lock_state(&FAILSAFE_TRIGGERED).clone() {
        return Err(error);
    }

    let position = match crate::screen::position() {
        Ok(position) => position,
        Err(_) => return Ok(()), // Preserve the existing fail-open policy.
    };
    if let Some(bounds) = crate::screen::displays()
        .ok()
        .and_then(|displays| LogicalRect::containing(&displays))
    {
        return check_position_in_bounds(config, position, bounds, Instant::now());
    }

    let size = match crate::screen::size() {
        Ok(size) => size,
        Err(_) => return Ok(()),
    };
    check_position(config, position, size, Instant::now())
}

fn check_position_in_bounds(
    config: &FailsafeConfig,
    position: Position,
    bounds: LogicalRect,
    now: Instant,
) -> Result<(), FailsafeError> {
    if !config.enabled || !is_failsafe_enabled() {
        lock_state(&FAILSAFE_DWELL).reset();
        return Ok(());
    }

    if let Some(error) = lock_state(&FAILSAFE_TRIGGERED).clone() {
        return Err(error);
    }

    let error = lock_state(&FAILSAFE_DWELL).check_bounds(config, position, bounds, now);
    if let Some(error) = error {
        *lock_state(&FAILSAFE_TRIGGERED) = Some(error.clone());
        return Err(error);
    }
    Ok(())
}

/// Check failsafe with default config
pub fn check_failsafe_default() -> Result<(), FailsafeError> {
    check_failsafe(&FailsafeConfig::default())
}

/// Guard that checks failsafe before and after operations
pub struct FailsafeGuard {
    config: FailsafeConfig,
}

impl FailsafeGuard {
    pub fn new() -> Self {
        Self {
            config: FailsafeConfig::default(),
        }
    }

    pub fn with_config(config: FailsafeConfig) -> Self {
        Self { config }
    }

    /// Check failsafe, returns Err if triggered
    pub fn check(&self) -> Result<(), FailsafeError> {
        check_failsafe(&self.config)
    }

    /// Run a closure with failsafe protection
    pub fn protect<F, T, E>(&self, f: F) -> Result<T, crate::error::Error>
    where
        F: FnOnce() -> Result<T, E>,
        E: Into<crate::error::Error>,
    {
        self.check()
            .map_err(|e| crate::error::Error::FailsafeTriggered(e.to_string()))?;
        let result = f().map_err(|e| e.into())?;
        self.check()
            .map_err(|e| crate::error::Error::FailsafeTriggered(e.to_string()))?;
        Ok(result)
    }
}

impl Default for FailsafeGuard {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn reset_state() {
        reset_failsafe();
        set_failsafe_enabled(true);
    }

    fn size() -> ScreenSize {
        ScreenSize {
            width: 1000,
            height: 800,
        }
    }

    #[test]
    fn detects_corners_in_negative_virtual_desktop_bounds() {
        let config = FailsafeConfig::default();
        let bounds = LogicalRect {
            x: -2560,
            y: -1440,
            width: 4480,
            height: 2520,
        };
        let cases = [
            (Position { x: -2560, y: -1440 }, FailsafeCorner::TopLeft),
            (Position { x: 1919, y: -1440 }, FailsafeCorner::TopRight),
            (Position { x: -2560, y: 1079 }, FailsafeCorner::BottomLeft),
            (Position { x: 1919, y: 1079 }, FailsafeCorner::BottomRight),
        ];
        for (position, corner) in cases {
            assert_eq!(
                detect_corner_in_bounds(position, bounds, &config),
                Some(corner)
            );
        }
        assert_eq!(
            detect_corner_in_bounds(Position { x: 0, y: 0 }, bounds, &config),
            None
        );
    }

    #[test]
    fn test_failsafe_toggle() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_state();
        set_failsafe_enabled(false);
        assert!(!is_failsafe_enabled());
        set_failsafe_enabled(true);
        assert!(is_failsafe_enabled());
    }

    #[test]
    fn test_failsafe_reset() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_state();
        assert!(!is_failsafe_triggered());
    }

    #[test]
    fn detects_all_corners() {
        let config = FailsafeConfig::default();
        let cases = [
            (Position { x: 0, y: 0 }, FailsafeCorner::TopLeft),
            (Position { x: 999, y: 0 }, FailsafeCorner::TopRight),
            (Position { x: 0, y: 799 }, FailsafeCorner::BottomLeft),
            (Position { x: 999, y: 799 }, FailsafeCorner::BottomRight),
        ];
        for (position, corner) in cases {
            assert_eq!(detect_corner(position, size(), &config), Some(corner));
        }
        assert_eq!(
            detect_corner(Position { x: 100, y: 100 }, size(), &config),
            None
        );
    }

    #[test]
    fn preserves_original_trigger_context() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_state();
        let config = FailsafeConfig::default();
        let now = Instant::now();
        let corner = Position { x: 999, y: 0 };
        let expected = FailsafeError {
            corner: FailsafeCorner::TopRight,
            position: (999, 0),
        };
        assert_eq!(
            check_position(&config, corner, size(), now),
            Err(expected.clone())
        );
        assert_eq!(
            check_position(&config, Position { x: 100, y: 100 }, size(), now),
            Err(expected)
        );
        reset_failsafe();
    }

    #[test]
    fn dwell_requires_continuous_corner_presence() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_state();
        let config = FailsafeConfig {
            dwell_time_ms: 100,
            ..FailsafeConfig::default()
        };
        let start = Instant::now();
        let corner = Position { x: 0, y: 0 };
        assert!(check_position(&config, corner, size(), start).is_ok());
        assert!(check_position(&config, corner, size(), start + Duration::from_millis(99)).is_ok());
        assert!(check_position(
            &config,
            Position { x: 100, y: 100 },
            size(),
            start + Duration::from_millis(100)
        )
        .is_ok());
        assert!(
            check_position(&config, corner, size(), start + Duration::from_millis(101)).is_ok()
        );
        assert!(
            check_position(&config, corner, size(), start + Duration::from_millis(150)).is_ok()
        );
        assert!(
            check_position(&config, corner, size(), start + Duration::from_millis(202)).is_err()
        );
        reset_failsafe();
    }
}
