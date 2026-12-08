//! Gestures: camera deltas and updates relative to where the camera is.

use mln_style::unitbezier::UnitBezier;

use super::transition::{FrameFn, physical_max_pitch};
use super::{BEARING, CameraCommandId, PITCH, Transform, TransformEvent, ZOOM};
use crate::camera::{
    AnimationOptions, AxisElasticity, CameraDelta, CameraElasticity, CameraError, CameraMomentum, CameraOptions,
    CameraUpdate, CameraUpdateMode, GesturePhase, GlobePanMode, TransitionOutcome,
};
use crate::geo::ScreenCoordinate;
use crate::map::events::{CameraChange, CameraChangeMode, CameraChangeSource, CameraParts};

/// Hyperbolic elastic rubber-band curve for non-negative overshoot: yields
/// smoothly with initial slope `1 - resistance` and asymptotically caps at
/// `limit`.
fn rubberband_positive(raw: f64, limit: f64, resistance: f64) -> f64 {
    let slope = 1.0 - resistance;
    if raw <= 0.0 || limit <= 0.0 || slope <= 0.0 {
        return 0.0;
    }
    (raw * slope * limit) / (raw * slope + limit)
}

/// Inverse of [`rubberband_positive`] so catching the camera mid-spring-back
/// continues smoothly from its current angle without jumping.
fn inverse_rubberband_positive(damped: f64, limit: f64, resistance: f64) -> f64 {
    let slope = 1.0 - resistance;
    if damped <= 0.0 || limit <= 0.0 || slope <= 0.0 {
        return 0.0;
    }
    let clamped = damped.min(limit * 0.98);
    (clamped * limit) / (slope * (limit - clamped))
}

fn rubberband_bearing(raw_deg: f64, elastic: AxisElasticity) -> f64 {
    rubberband_positive(raw_deg.abs(), elastic.overshoot, elastic.resistance).copysign(raw_deg)
}

fn inverse_rubberband_bearing(bearing_deg: f64, elastic: AxisElasticity) -> f64 {
    let wrapped = mln_style::math::wrap(bearing_deg, -180.0, 180.0);
    inverse_rubberband_positive(wrapped.abs(), elastic.overshoot, elastic.resistance).copysign(wrapped)
}

/// The plane a continuous flat drag holds across its steps.
#[derive(Clone, Copy, Debug)]
pub(super) enum DragPlane {
    /// Holds the grabbed ground at this elevation (meters above sea level),
    /// clamped below the eye on each step.
    Height(f64),
    /// The drag grabbed undrawn terrain below the horizon and pans on the
    /// center's plane instead.
    Center,
}

/// The gesture that camera deltas and updates with a phase make.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct GestureState {
    /// Between its first `Begin` or `Update` and its `End` or `Cancel`.
    pub(super) active: bool,
    /// Counts gestures, so that an earlier gesture's momentum doesn't end a
    /// later gesture.
    serial: u64,
    /// The fields the gesture changed (`ZOOM`, `BEARING`, `PITCH`), which
    /// alone may settle.
    changed: u16,
    /// The altitude the gesture holds over terrain, once it took it
    /// (see `terrain`).
    pub(super) altitude: Option<f64>,
    /// The last cursor position and captured drag plane of a continuous flat
    /// pan gesture.
    pub(super) pan_hold: Option<(ScreenCoordinate, DragPlane)>,
    /// Globe pan mode of the active gesture.
    pub(super) globe_pan_mode: GlobePanMode,
    /// Elastic overscroll settings of the active gesture.
    pub(super) elasticity: CameraElasticity,
    /// Accumulated raw bearing delta (degrees) while rubber-banding a rotation
    /// gesture past `BearingLimit::NorthUpBeyond`.
    pub(super) bearing_rubberband: Option<f64>,
    /// Accumulated raw pitch overshoot (degrees above `max_pitch_now`) while
    /// rubber-banding a tilt gesture past `CameraLimits::max_pitch`.
    pub(super) pitch_rubberband: Option<f64>,
}

impl GestureState {
    /// Records the fields a gesture's change moves.
    fn change(&mut self, parts: CameraParts) {
        self.changed |= (if parts.zoom { ZOOM } else { 0 })
            | (if parts.bearing { BEARING } else { 0 })
            | (if parts.pitch { PITCH } else { 0 });
    }

    /// Drops the snaps of the parts the gesture didn't change: only what it
    /// changed settles.
    fn mask_snaps(&self, momentum: &mut CameraMomentum) {
        for (part, field) in
            [(&mut momentum.zoom, ZOOM), (&mut momentum.bearing, BEARING), (&mut momentum.pitch, PITCH)]
        {
            if self.changed & field == 0 {
                part.snap = None;
            }
        }
    }
}

fn gesture_source(phase: GesturePhase) -> CameraChangeSource {
    if phase == GesturePhase::None { CameraChangeSource::Command } else { CameraChangeSource::Gesture }
}

impl Transform {
    /// Moves the camera relative to where it is, as a gesture does
    /// (the C API's `mln_map_apply_camera_delta`). See
    /// [`CameraDelta`].
    pub(crate) fn apply_camera_delta(&mut self, delta: &CameraDelta) -> Result<CameraCommandId, CameraError> {
        delta.validate()?;
        Ok(self.command(|transform| transform.apply_camera_delta_now(delta)))
    }

    fn apply_camera_delta_now(&mut self, delta: &CameraDelta) {
        let source = gesture_source(delta.phase);
        // A command reports no parts.
        let gesture = delta.phase != GesturePhase::None;
        let pan = CameraParts {
            pan: gesture && delta.offset.is_some_and(|o| o.x != 0.0 || o.y != 0.0),
            ..CameraParts::default()
        };
        let ease = CameraParts {
            zoom: gesture && delta.scale.is_some_and(|scale| scale != 1.0),
            bearing: gesture && delta.bearing.is_some_and(|bearing| bearing != 0.0),
            pitch: gesture && delta.pitch.is_some_and(|pitch| pitch != 0.0),
            ..CameraParts::default()
        };
        let pans = delta.offset.is_some();
        let eases = delta.scale.is_some() || delta.bearing.is_some() || delta.pitch.is_some();
        // With momentum, the command's end is the momentum's, and the delta's
        // own changes, which can't animate, apply before it starts.
        // Otherwise the pan and the ease end the command together.
        let parts = match delta.momentum {
            Some(_) => AnimationOptions::default(),
            None => delta.animation,
        };
        self.silent = delta.momentum.is_some();
        self.join_ends(u32::from(pans) + u32::from(eases));
        self.gesture_phase_before(delta.phase);
        self.gesture.globe_pan_mode = delta.globe_pan_mode;
        self.gesture.elasticity = delta.elasticity;
        let was_north_up_locked = self.state.is_north_up_now();
        self.gesture.change(ease);
        self.with_source(source, |transform| {
            if let Some(offset) = delta.offset {
                // Validation keeps the offset finite, so it has a LatLng. The
                // anchor is the point the drag holds, which the globe keeps
                // under it.
                transform.with_parts(pan, |transform| {
                    let _ = transform.move_by_with_mode(&offset, delta.anchor, delta.globe_pan_mode, &parts);
                });
            }
            if eases {
                let current = transform.camera_options(None);
                let bearing_locked = gesture && delta.bearing.is_some() && transform.state.is_north_up_now();
                let mut bearing_rubberband_active = false;
                let bearing = match delta.bearing {
                    Some(d_bearing) if bearing_locked => match delta.elasticity.bearing {
                        Some(elastic) if elastic.overshoot > 1e-4 => {
                            bearing_rubberband_active = true;
                            let start_bearing = current.bearing.unwrap_or(0.0);
                            let raw = transform
                                .gesture
                                .bearing_rubberband
                                .get_or_insert_with(|| inverse_rubberband_bearing(start_bearing, elastic));
                            *raw += d_bearing;
                            Some(rubberband_bearing(*raw, elastic))
                        }
                        _ => {
                            transform.gesture.bearing_rubberband = None;
                            Some(0.0)
                        }
                    },
                    Some(d_bearing) => {
                        transform.gesture.bearing_rubberband = None;
                        Some(current.bearing.unwrap_or(0.0) + d_bearing)
                    }
                    None => None,
                };
                let (resting_max_deg, pitch_headroom_deg) =
                    transform.pitch_rubberband_limits_deg(delta.elasticity.pitch);
                let pitch = match (delta.pitch, delta.elasticity.pitch) {
                    (Some(d_pitch), Some(elastic)) if gesture && pitch_headroom_deg > 1e-4 => {
                        let start_pitch = current.pitch.unwrap_or(0.0);
                        let raw = match transform.gesture.pitch_rubberband {
                            Some(prev) => prev + d_pitch,
                            None if start_pitch > resting_max_deg + 1e-6 => {
                                inverse_rubberband_positive(
                                    start_pitch - resting_max_deg,
                                    pitch_headroom_deg,
                                    elastic.resistance,
                                ) + d_pitch
                            }
                            None => start_pitch + d_pitch - resting_max_deg,
                        };
                        if raw > 0.0 {
                            transform.gesture.pitch_rubberband = Some(raw);
                            Some(resting_max_deg + rubberband_positive(raw, pitch_headroom_deg, elastic.resistance))
                        } else {
                            transform.gesture.pitch_rubberband = None;
                            Some(resting_max_deg + raw)
                        }
                    }
                    (Some(d_pitch), _) => {
                        transform.gesture.pitch_rubberband = None;
                        Some(current.pitch.unwrap_or(0.0) + d_pitch)
                    }
                    (None, _) => None,
                };
                // Rubber-banded bearing/tilt twists pivot cleanly around the
                // center unless zoom is also actively anchored in the same step.
                let rubberband_active = bearing_rubberband_active || transform.gesture.pitch_rubberband.is_some();
                let anchor = if rubberband_active && delta.scale.is_none() { None } else { delta.anchor };
                let target = CameraOptions {
                    zoom: delta.scale.map(|scale| current.zoom.unwrap_or(0.0) + scale.log2()),
                    bearing,
                    pitch,
                    anchor,
                    ..CameraOptions::default()
                };
                transform.with_parts(ease, |transform| transform.ease_to(&target, &parts));
            }
        });
        self.silent = false;

        // If the gesture zoomed back inside `BearingLimit::NorthUpBeyond`,
        // release any active bearing rubber-band immediately.
        let now_north_up_locked = self.state.is_north_up_now();
        if !now_north_up_locked {
            self.gesture.bearing_rubberband = None;
        }
        // Keep an active pitch rubber-band in sync with concurrent zoom changes.
        if let (Some(raw), Some(elastic)) = (self.gesture.pitch_rubberband, delta.elasticity.pitch) {
            let (resting_max_deg, headroom_deg) = self.pitch_rubberband_limits_deg(Some(elastic));
            if headroom_deg <= 1e-4 {
                self.gesture.pitch_rubberband = None;
            } else if delta.scale.is_some() {
                let ceiling = physical_max_pitch(self.state.limits().max_pitch.max());
                let damped = mln_style::math::deg2rad(
                    resting_max_deg + rubberband_positive(raw, headroom_deg, elastic.resistance),
                );
                self.state.set_pitch(damped.min(ceiling));
            }
        }
        let ending = matches!(delta.phase, GesturePhase::End | GesturePhase::Cancel);
        let released_rubberband = ending && self.gesture.bearing_rubberband.take().is_some();
        let released_pitch_rubberband = ending && self.gesture.pitch_rubberband.take().is_some();
        let enforce_north_up = now_north_up_locked
            && (released_rubberband
                || (self.gesture.bearing_rubberband.is_none()
                    && (!self.view().is_globe()
                        || delta.globe_pan_mode == GlobePanMode::Turntable
                        || !was_north_up_locked)));
        let pitch_above_limit = self.view().pitch() > self.state.max_pitch_now() + 1e-4;
        let enforce_pitch_spring =
            released_pitch_rubberband || (ending && pitch_above_limit && self.gesture.pitch_rubberband.is_none());

        match delta.momentum {
            Some(mut momentum) => {
                self.gesture.mask_snaps(&mut momentum);
                if enforce_north_up {
                    momentum.bearing.glide = None;
                    momentum.bearing.snap = None;
                }
                if enforce_pitch_spring {
                    momentum.pitch.glide = None;
                    momentum.pitch.snap = None;
                }
                // The gesture ends as its momentum starts, rather than in
                // `gesture_phase_after`, so that a momentum with nothing to
                // move, which ends at once, ends it too.
                self.gesture.active = false;
                let serial = self.gesture.serial;
                self.with_source(CameraChangeSource::Momentum, |transform| {
                    transform.start_momentum_now(
                        &momentum,
                        &delta.animation,
                        Some(serial),
                        delta.globe_pan_mode,
                        delta.elasticity.bearing,
                    );
                });
            }
            None if !pans && !eases => self.end_unstarted(&delta.animation, TransitionOutcome::Completed),
            None => {}
        }
        self.gesture_phase_after(delta.phase, delta.momentum.is_some());
        if enforce_north_up && self.view().angle().abs() > 1e-4 && !self.has_active_bearing_transition() {
            self.start_north_up_ease(delta.elasticity.bearing);
        }
        if enforce_pitch_spring && pitch_above_limit && !self.has_active_pitch_spring() {
            self.start_pitch_spring_ease(delta.elasticity.pitch);
        }
    }

    /// Moves the camera to absolute values, as a command or a gesture
    /// (the C API's `mln_map_update_camera`). See [`CameraUpdate`].
    pub(crate) fn update_camera(&mut self, update: &CameraUpdate) -> CameraCommandId {
        self.command(|transform| transform.update_camera_now(update))
    }

    fn update_camera_now(&mut self, update: &CameraUpdate) {
        self.gesture_phase_before(update.phase);
        let was_north_up_locked = self.state.is_north_up_now();
        let mut parts = CameraParts::default();
        if update.phase != GesturePhase::None {
            // A gesture's update can repeat a field it doesn't change.
            let current = self.camera_options(None);
            let changes = |value: Option<f64>, now: Option<f64>| value.is_some() && value != now;
            parts = CameraParts {
                pan: update.camera.center.is_some() && update.camera.center != current.center,
                zoom: changes(update.camera.zoom, current.zoom),
                bearing: changes(update.camera.bearing, current.bearing),
                pitch: changes(update.camera.pitch, current.pitch),
            };
            self.gesture.change(parts);
        }
        self.with_source(gesture_source(update.phase), |transform| {
            transform.with_parts(parts, |transform| match update.mode {
                CameraUpdateMode::Jump => {
                    transform.ease(&update.camera, &AnimationOptions { duration: None, ..update.animation });
                }
                CameraUpdateMode::Ease => transform.ease(&update.camera, &update.animation),
                CameraUpdateMode::Fly => transform.fly(&update.camera, &update.animation, false),
            });
        });
        self.gesture_phase_after(update.phase, false);
        if self.state.is_north_up_now()
            && self.view().angle().abs() > 1e-4
            && !self.has_active_bearing_transition()
            && (!self.view().is_globe()
                || self.gesture.globe_pan_mode == GlobePanMode::Turntable
                || !was_north_up_locked)
        {
            self.start_north_up_ease(self.gesture.elasticity.bearing.or(Some(AxisElasticity::BEARING)));
        }
    }

    /// Whether an active animated transition currently owns `BEARING`.
    pub(super) fn has_active_bearing_transition(&self) -> bool {
        self.transitions.iter().any(|t| t.fields & BEARING != 0 && !t.duration.is_zero())
    }

    /// `(resting_max_pitch_deg, headroom_deg)` for elastic tilt rubber-banding
    /// above `state.max_pitch_now()`, bounded by the physical rendering
    /// ceiling.
    fn pitch_rubberband_limits_deg(&self, elastic: Option<AxisElasticity>) -> (f64, f64) {
        let resting_max_deg = mln_style::math::rad2deg(self.state.max_pitch_now());
        let Some(elastic) = elastic else {
            return (resting_max_deg, 0.0);
        };
        if self.view().size().is_empty() || elastic.overshoot <= 0.0 {
            return (resting_max_deg, 0.0);
        }
        let physical_max_deg = mln_style::math::rad2deg(physical_max_pitch(self.state.limits().max_pitch.max()));
        let headroom_deg = (physical_max_deg - resting_max_deg).clamp(0.0, elastic.overshoot);
        (resting_max_deg, headroom_deg)
    }

    /// Whether an active animated transition currently owns `PITCH` as an
    /// elastic spring-back.
    pub(super) fn has_active_pitch_spring(&self) -> bool {
        self.transitions.iter().any(|t| t.allow_pitch_overshoot && t.fields & PITCH != 0 && !t.duration.is_zero())
    }

    /// Smoothly springs pitch back down to `state.max_pitch_now()` after a
    /// rubber-banded tilt gesture is released, without disturbing center, zoom,
    /// bearing, or the caller's command completion accounting.
    pub(super) fn start_pitch_spring_ease(&mut self, elastic: Option<AxisElasticity>) {
        let start_pitch = self.view().pitch();
        let max_pitch = self.state.max_pitch_now();
        if start_pitch <= max_pitch + 1e-4 {
            if start_pitch > max_pitch {
                self.state.set_pitch(max_pitch);
            }
            return;
        }
        let Some(elastic) = elastic else {
            self.state.set_pitch(max_pitch);
            return;
        };
        if elastic.duration.is_zero() {
            self.state.set_pitch(max_pitch);
            return;
        }
        let start_pitch_deg = mln_style::math::rad2deg(start_pitch);
        let [x1, y1, x2, y2] = elastic.easing;
        let was_silent = std::mem::replace(&mut self.silent, true);
        let animation = AnimationOptions {
            duration: Some(elastic.duration),
            easing: Some(UnitBezier::new(x1, y1, x2, y2)),
            ..AnimationOptions::default()
        };
        let camera = CameraOptions { pitch: Some(mln_style::math::rad2deg(max_pitch)), ..CameraOptions::default() };
        let frame: FrameFn = Box::new(move |state, k| {
            let target_deg = mln_style::math::rad2deg(state.max_pitch_now()).min(start_pitch_deg);
            let pitch_deg = start_pitch_deg + (target_deg - start_pitch_deg) * k;
            CameraOptions { pitch: Some(pitch_deg), ..CameraOptions::default() }
        });
        self.with_source(CameraChangeSource::Gesture, |transform| {
            transform.with_parts(CameraParts { pitch: true, ..CameraParts::default() }, |transform| {
                transform.start_transition(&camera, &animation, frame, None, elastic.duration, false);
                if let Some(transition) = transform.transitions.last_mut() {
                    transition.allow_pitch_overshoot = true;
                }
            });
        });
        self.silent = was_silent;
    }

    /// Smoothly eases bearing back to north (`0°`) using the bearing
    /// elasticity's duration and easing curve without disturbing zoom, center,
    /// pitch, or the caller's command completion accounting.
    pub(super) fn start_north_up_ease(&mut self, elastic: Option<AxisElasticity>) {
        if self.view().angle().abs() <= 1e-4 {
            self.state.set_angle(0.0);
            return;
        }
        let Some(elastic) = elastic else {
            self.state.set_angle(0.0);
            return;
        };
        if elastic.duration.is_zero() {
            self.state.set_angle(0.0);
            return;
        }
        let [x1, y1, x2, y2] = elastic.easing;
        let was_silent = std::mem::replace(&mut self.silent, true);
        let animation = AnimationOptions {
            duration: Some(elastic.duration),
            easing: Some(UnitBezier::new(x1, y1, x2, y2)),
            ..AnimationOptions::default()
        };
        self.with_source(CameraChangeSource::Gesture, |transform| {
            transform.with_parts(CameraParts { bearing: true, ..CameraParts::default() }, |transform| {
                transform.ease_to(&CameraOptions { bearing: Some(0.0), ..CameraOptions::default() }, &animation);
            });
        });
        self.silent = was_silent;
    }

    /// `Begin` cancels the running commands, and `Begin` and `Update` mark
    /// the gesture, before its change applies, so that the change follows
    /// the gesture rules (an ease doesn't fly, and wraps the longitude as a
    /// drag). The first phase after a gesture ended starts a new one, which
    /// an earlier gesture's momentum no longer ends.
    fn gesture_phase_before(&mut self, phase: GesturePhase) {
        if phase != GesturePhase::None && (phase == GesturePhase::Begin || !self.gesture.active) {
            self.gesture = GestureState { serial: self.gesture.serial.wrapping_add(1), ..GestureState::default() };
        }
        if phase == GesturePhase::Begin {
            self.cancel_transitions();
        }
        if matches!(phase, GesturePhase::Begin | GesturePhase::Update) {
            self.gesture.active = true;
            self.gesture_in_progress = true;
        }
    }

    /// `Cancel` cancels the running commands after its change applies, and
    /// `End` and `Cancel` end the gesture: at once, or when its momentum
    /// ends. A gesture that ends at once comes to rest
    /// ([`Self::come_to_rest`]), and reports the camera's change if that
    /// moves it, though the picture stays.
    fn gesture_phase_after(&mut self, phase: GesturePhase, momentum: bool) {
        if phase == GesturePhase::Cancel {
            self.cancel_transitions();
        }
        if matches!(phase, GesturePhase::End | GesturePhase::Cancel) {
            self.gesture.active = false;
            if !momentum {
                self.gesture_in_progress = false;
                if self.come_to_rest() {
                    // Coming to rest moves no part.
                    let change = CameraChange {
                        mode: CameraChangeMode::Immediate,
                        source: CameraChangeSource::Gesture,
                        parts: CameraParts::default(),
                    };
                    self.emit(TransformEvent::CameraWillChange(change));
                    self.emit(TransformEvent::CameraDidChange(change));
                }
            }
        }
    }

    /// Runs `start` with the commands it starts reporting `parts` as what
    /// they move.
    fn with_parts<R>(&mut self, parts: CameraParts, start: impl FnOnce(&mut Self) -> R) -> R {
        let previous = std::mem::replace(&mut self.parts, parts);
        let result = start(self);
        self.parts = previous;
        result
    }

    /// The end of a gesture's momentum ends the gesture, unless another
    /// gesture started since. The caller brings the camera to rest.
    pub(super) fn end_gesture_momentum(&mut self, gesture: Option<u64>) {
        if gesture == Some(self.gesture.serial) && !self.gesture.active {
            self.gesture_in_progress = false;
        }
    }

    #[cfg(test)]
    pub(crate) fn set_gesture_in_progress(&mut self, in_progress: bool) {
        self.gesture_in_progress = in_progress;
    }

    #[must_use]
    pub(crate) fn is_gesture_in_progress(&self) -> bool {
        self.gesture_in_progress
    }
}
