use mln_style::unitbezier::UnitBezier;

/// We can choose to constrain the map both horizontally or vertically, only
/// vertically e.g. while panning, or screen to the specified bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ConstrainMode {
    None,
    #[default]
    HeightOnly,
    WidthAndHeight,
    Screen,
}

/// How pan, fling, and anchored zoom gestures move the camera on a globe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum GlobePanMode {
    /// Holds the camera's bearing fixed while panning: at whole-planet zoom,
    /// horizontal motion turns the planet about its polar axis (in the
    /// camera's bearing frame) and vertical motion travels along the meridian,
    /// clamping cleanly at the poles; as you zoom in, it blends seamlessly
    /// into holding the grabbed surface point 1:1 under the pointer.
    #[default]
    Turntable = 0,
    /// Turns the planet freely in 3D like a physical trackball: the grabbed
    /// point stays under the pointer everywhere—including over the poles—and
    /// the bearing turns naturally with the planet.
    Trackball = 1,
}

/// Smoothly tapers a camera property to zero as the camera pulls away from the
/// Earth's surface, measured by physical camera-to-center distance in meters.
///
/// Applies identically across flat and globe projections; using physical
/// distance instead of Mercator zoom keeps the taper invariant across
/// latitude, viewport height, and field of view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceTaper {
    /// Camera-to-center distance in meters where tapering begins (`factor = 1.0`).
    pub start_distance: f64,
    /// Camera-to-center distance in meters where tapering completes (`factor = 0.0`).
    pub end_distance: f64,
    /// Control points `[x1, y1, x2, y2]` of the cubic Bézier easing curve
    /// (`x1` and `x2` in `0.0..=1.0`) over normalized log-distance progress
    /// from `start_distance` (`0.0`) to `end_distance` (`1.0`).
    pub easing: [f64; 4],
}

impl DistanceTaper {
    /// Symmetric CSS `ease-in-out` curve (`[0.42, 0.0, 0.58, 1.0]`): enters
    /// and exits tapering smoothly with zero velocity kinks during steady zoom.
    pub const EASE_IN_OUT: [f64; 4] = [0.42, 0.0, 0.58, 1.0];

    /// Default low-zoom pitch taper: full pitch up to 50 km camera distance
    /// (streets, cities, close terrain), tapering smoothly to 0° by 2,000 km
    /// (country/regional view).
    pub const DEFAULT_PITCH: Self =
        Self { start_distance: 50_000.0, end_distance: 2_000_000.0, easing: Self::EASE_IN_OUT };

    /// Whether the taper's distances and Bézier control points are valid:
    /// finite positive `start_distance`, finite `end_distance >= start_distance`,
    /// finite easing coordinates, and `x1`/`x2` within `0.0..=1.0`.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.start_distance.is_finite()
            && self.end_distance.is_finite()
            && self.start_distance > 0.0
            && self.end_distance >= self.start_distance
            && self.easing.iter().all(|v| v.is_finite())
            && (0.0..=1.0).contains(&self.easing[0])
            && (0.0..=1.0).contains(&self.easing[2])
    }

    /// Evaluates the taper at `distance_meters`: `1.0` at or below
    /// `start_distance`, `0.0` at or above `end_distance`, eased smoothly in
    /// log-distance between them. Returns `1.0` if the taper or distance is
    /// invalid.
    #[must_use]
    pub fn factor(&self, distance_meters: f64) -> f64 {
        if !self.is_valid() || !distance_meters.is_finite() {
            return 1.0;
        }
        if distance_meters <= self.start_distance {
            return 1.0;
        }
        if distance_meters >= self.end_distance {
            return 0.0;
        }
        let log_span = (self.end_distance / self.start_distance).ln();
        if log_span <= 0.0 || !log_span.is_finite() {
            return 0.0;
        }
        let progress = ((distance_meters / self.start_distance).ln() / log_span).clamp(0.0, 1.0);
        let [x1, y1, x2, y2] = self.easing;
        let eased = UnitBezier::new(x1, y1, x2, y2).solve(progress, 1e-6);
        (1.0 - eased).clamp(0.0, 1.0)
    }
}
