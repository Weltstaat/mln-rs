use mln_style::geo::LatLngBounds;

use crate::camera::camera_limits::{BearingLimit, MaxPitch};

/// Holds options to limit where a map's camera may rest. All fields are
/// optional; omitted fields keep their current values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoundOptions {
    /// Sets the latitude and longitude bounds to which the camera center is
    /// constrained.
    pub bounds: Option<LatLngBounds>,
    /// Sets the maximum zoom level.
    pub max_zoom: Option<f64>,
    /// Sets the minimum zoom level.
    pub min_zoom: Option<f64>,
    /// Sets the maximum pitch ceiling, in degrees (fixed or distance-tapered).
    pub max_pitch: Option<MaxPitch>,
    /// Sets the minimum pitch, in degrees.
    pub min_pitch: Option<f64>,
    /// Sets the bearing constraint (free or north-up beyond a camera distance).
    pub bearing: Option<BearingLimit>,
}
