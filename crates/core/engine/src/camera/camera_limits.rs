//! Where a map's camera may go: its bounds and the zoom, pitch, and bearing
//! limits it may rest within.

use mln_style::constants::DEFAULT_MAX_ZOOM;
use mln_style::error::Error;
use mln_style::geo::LatLngBounds;

use crate::camera::constants::{DEFAULT_PITCH_MAX, MAX_ZOOM, MIN_ZOOM, PITCH_MAX, PITCH_MIN};
use crate::camera::mode::DistanceTaper;

/// The narrowest field of view a camera may take, in radians.
pub const MIN_FIELD_OF_VIEW: f64 = 0.1 * std::f64::consts::PI / 180.0;
/// The widest field of view a camera may take, in radians.
pub const MAX_FIELD_OF_VIEW: f64 = 150.0 * std::f64::consts::PI / 180.0;

/// Maximum pitch ceiling for a map's camera: either fixed across all distances
/// or tapered smoothly toward `0°` as the camera pulls away from the surface.
///
/// Stored in degrees in [`BoundOptions`](crate::camera::BoundOptions) and
/// [`CameraBounds`](crate::map::CameraBounds), and in radians inside
/// [`CameraLimits`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MaxPitch {
    /// Fixed pitch ceiling across all camera distances.
    Fixed(f64),
    /// Peak pitch `max` up to `taper.start_distance`, tapering smoothly toward
    /// `0°` by `taper.end_distance` in log camera-to-center distance.
    Tapered { max: f64, taper: DistanceTaper },
}

impl MaxPitch {
    /// Peak pitch ceiling regardless of distance.
    #[must_use]
    pub const fn max(self) -> f64 {
        match self {
            Self::Fixed(max) | Self::Tapered { max, .. } => max,
        }
    }

    /// The distance taper, if this ceiling tapers with camera distance.
    #[must_use]
    pub const fn taper(self) -> Option<DistanceTaper> {
        match self {
            Self::Fixed(_) => None,
            Self::Tapered { taper, .. } => Some(taper),
        }
    }

    /// Evaluates the pitch ceiling at `distance_meters` (in the same unit as
    /// `max`).
    #[must_use]
    pub fn at(self, distance_meters: f64) -> f64 {
        match self {
            Self::Fixed(max) => max,
            Self::Tapered { max, taper } => max * taper.factor(distance_meters),
        }
    }

    /// Maps the peak `max` value (for example converting degrees to radians or
    /// clamping) while preserving any taper.
    #[must_use]
    pub fn map(self, f: impl FnOnce(f64) -> f64) -> Self {
        match self {
            Self::Fixed(max) => Self::Fixed(f(max)),
            Self::Tapered { max, taper } => Self::Tapered { max: f(max), taper },
        }
    }

    /// Whether the peak pitch and optional taper are valid.
    #[must_use]
    pub fn is_valid(self) -> bool {
        match self {
            Self::Fixed(max) => max.is_finite(),
            Self::Tapered { max, taper } => max.is_finite() && taper.is_valid(),
        }
    }
}

/// Bearing constraint on a map's camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum BearingLimit {
    /// Bearing is unconstrained at all camera distances.
    #[default]
    Free,
    /// Bearing returns to north (`0°`) once camera-to-center distance reaches
    /// `distance` meters on both flat and globe projections.
    NorthUpBeyond {
        /// Camera-to-center distance threshold in meters (finite and positive).
        distance: f64,
    },
}

impl BearingLimit {
    /// Default north-up distance threshold: 2,000 km camera distance.
    pub const DEFAULT_NORTH_UP_DISTANCE: f64 = 2_000_000.0;

    /// Default low-zoom north-up limit (2,000 km).
    pub const DEFAULT_NORTH_UP: Self = Self::NorthUpBeyond { distance: Self::DEFAULT_NORTH_UP_DISTANCE };

    /// Whether the bearing constraint is valid.
    #[must_use]
    pub fn is_valid(self) -> bool {
        match self {
            Self::Free => true,
            Self::NorthUpBeyond { distance } => distance.is_finite() && distance > 0.0,
        }
    }

    /// Whether north-up is active at `distance_meters`.
    #[must_use]
    pub fn is_north_up_at(self, distance_meters: f64) -> bool {
        match self {
            Self::Free => false,
            Self::NorthUpBeyond { distance } => {
                distance.is_finite() && distance > 0.0 && distance_meters.is_finite() && distance_meters >= distance
            }
        }
    }
}

/// The limits a map's camera rests within.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraLimits {
    /// The area the center stays within, or `None` when no area limits it.
    pub bounds: Option<LatLngBounds>,
    pub min_zoom: f64,
    pub max_zoom: f64,
    /// The least pitch, in radians.
    pub min_pitch: f64,
    /// The pitch ceiling, in radians (fixed or distance-tapered).
    pub max_pitch: MaxPitch,
    /// Bearing constraint (free or north-up beyond a camera distance).
    pub bearing: BearingLimit,
}

impl Default for CameraLimits {
    fn default() -> Self {
        CameraLimits {
            bounds: None,
            min_zoom: MIN_ZOOM,
            max_zoom: f64::from(DEFAULT_MAX_ZOOM),
            min_pitch: PITCH_MIN,
            max_pitch: MaxPitch::Fixed(DEFAULT_PITCH_MAX),
            bearing: BearingLimit::Free,
        }
    }
}

impl CameraLimits {
    /// The widest limits that any map allows.
    #[must_use]
    pub(crate) fn widest() -> Self {
        CameraLimits { max_zoom: MAX_ZOOM, max_pitch: MaxPitch::Fixed(PITCH_MAX), ..CameraLimits::default() }
    }

    /// The resting maximum pitch at `distance_meters`, in radians (never below
    /// `min_pitch`).
    #[must_use]
    pub fn max_pitch_at(&self, distance_meters: f64) -> f64 {
        self.max_pitch.at(distance_meters).max(self.min_pitch)
    }

    /// These limits with each zoom and pitch clamped to the range that any
    /// map allows, or `Err` for limits that leave the camera nowhere to go:
    /// a number that isn't finite, a minimum above its maximum, invalid taper
    /// or bearing threshold, or invalid bounds. Infinite bounds become `None`.
    pub(crate) fn validated(self) -> Result<Self, Error> {
        if ![self.min_zoom, self.max_zoom, self.min_pitch, self.max_pitch.max()].iter().all(|value| value.is_finite()) {
            return Err(Error::invalid_argument("camera limits must be finite"));
        }
        if !self.max_pitch.is_valid() {
            return Err(Error::invalid_argument("camera max_pitch taper is invalid"));
        }
        if !self.bearing.is_valid() {
            return Err(Error::invalid_argument("camera bearing limit is invalid"));
        }
        if self.bounds.is_some_and(|bounds| !bounds.valid()) {
            return Err(Error::invalid_argument("camera bounds are invalid"));
        }
        if self.min_zoom > self.max_zoom {
            return Err(Error::invalid_argument("the minimum zoom must be at most the maximum zoom"));
        }
        if self.min_pitch > self.max_pitch.max() {
            return Err(Error::invalid_argument("the minimum pitch must be at most the maximum pitch"));
        }
        Ok(CameraLimits {
            bounds: self.bounds.filter(|bounds| *bounds != LatLngBounds::infinite()),
            min_zoom: self.min_zoom.clamp(MIN_ZOOM, MAX_ZOOM),
            max_zoom: self.max_zoom.clamp(MIN_ZOOM, MAX_ZOOM),
            min_pitch: self.min_pitch.clamp(PITCH_MIN, PITCH_MAX),
            max_pitch: self.max_pitch.map(|max| max.clamp(PITCH_MIN, PITCH_MAX)),
            bearing: self.bearing,
        })
    }
}
