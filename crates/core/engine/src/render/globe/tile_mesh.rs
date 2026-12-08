use mln_style::constants::EXTENT;
use mln_style::subdivision_granularity::SubdivisionGranularitySetting;
use mln_style::tile_id::CanonicalTileID;

use crate::camera::View;
use crate::render::globe::{NORTH_POLE_Y, SOUTH_POLE_Y};

const EXTENT_STENCIL_BORDER: i32 = EXTENT / 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TileMeshOptions {
    /// Quads per axis; 1 is the plain tile quad. Capped so that every index
    /// fits in 16 bits.
    pub(crate) granularity: u32,
    /// Adds a ring of quads `EXTENT / 128` units outside the tile, for
    /// stencil masks.
    pub(crate) generate_borders: bool,
    /// Replaces the north border with geometry reaching the north pole
    /// vertex.
    pub(crate) extend_to_north_pole: bool,
    pub(crate) extend_to_south_pole: bool,
}

impl Default for TileMeshOptions {
    fn default() -> Self {
        TileMeshOptions {
            granularity: 1,
            generate_borders: false,
            extend_to_north_pole: false,
            extend_to_south_pole: false,
        }
    }
}

/// A grid over a tile on the globe: its vertices' `x, y` in tile units,
/// and its triangles, counter-clockwise in tile space, of 16-bit indexes.
/// A vertex at [`NORTH_POLE_Y`] or [`SOUTH_POLE_Y`] is at the pole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TileMesh {
    pub vertices: Vec<[i16; 2]>,
    pub triangles: Vec<[u16; 3]>,
}

/// The grid that draws the tile `canonical` on the globe, of `granularity`
/// cells per axis, reaching the poles where it touches them, and with a
/// border outside the tile if `generate_borders`, for stencil masks.
#[must_use]
pub fn tile_mesh(canonical: &CanonicalTileID, generate_borders: bool, granularity: u32) -> TileMesh {
    create_tile_mesh(TileMeshOptions {
        granularity,
        generate_borders,
        extend_to_north_pole: canonical.y == 0,
        extend_to_south_pole: canonical.y == (1u32 << canonical.z) - 1,
    })
}

/// How many zoom levels finer than a view's zoom the tiles are whose edges
/// keep a cell's chords within a sixteenth of a pixel of the sphere, half
/// of `log2(256π * 16)`: a cell's diagonal sags `R θ² / 4` below the sphere
/// for a cell `θ` radians across, at most at the equator, where a pixel of
/// a view at zoom `z` is `2π R / 512 / 2^z` across. The sag falls with the
/// square of the cell's size, so the grid's zoom rises half as fast as the
/// view's.
const SAG_ZOOMS: f64 = 13.651_5 / 2.0;

/// The pitch past which [`grid_zoom`] counts the ground nearest the camera
/// as drawing no larger, which bounds the grid of a camera pitched toward
/// the horizon.
const MAX_NEAR_PITCH: f64 = 85.0 * std::f64::consts::PI / 180.0;

/// The zoom of the tiles whose edges the globe's grids follow in `view`
/// ([`grid_cells`]), from the view's zoom where the ground draws largest:
/// at the center of an unpitched view, and nearer the camera of a pitched
/// one, by as much as the center's distance from the camera over the
/// camera's height. Never coarser than zoom 7, whose tiles split the whole
/// planet finely enough for its outline.
#[must_use]
pub fn grid_zoom(view: &View) -> u8 {
    let pitch = view.pitch().clamp(0.0, MAX_NEAR_PITCH);
    let nearest = view.zoom() - pitch.cos().log2();
    (nearest / 2.0 + SAG_ZOOMS).ceil().clamp(7.0, 30.0) as u8
}

/// Cells per axis of the globe's grid over a tile at `zoom`, which split it
/// into the tiles of `grid_zoom` ([`grid_zoom`]), so that the grids of
/// neighboring tiles of any zoom meet edge to edge; at most the globe's
/// granularity for tiles ([`SubdivisionGranularitySetting::globe`]).
#[must_use]
pub fn grid_cells(zoom: u8, grid_zoom: u8) -> u32 {
    let most = SubdivisionGranularitySetting::globe().tile.granularity_for_zoom_level(zoom);
    1u32.checked_shl(u32::from(grid_zoom.saturating_sub(zoom))).unwrap_or(u32::MAX).min(most)
}

/// A grid mesh covering one tile, optionally with borders and pole caps.
/// Triangles are counter-clockwise in tile space.
#[must_use]
pub(crate) fn create_tile_mesh(options: TileMeshOptions) -> TileMesh {
    let extra_quads_x: i32 = if options.generate_borders { 2 } else { 0 };
    let extra_quads_y = i32::from(options.extend_to_north_pole || options.generate_borders)
        + i32::from(options.extend_to_south_pole || options.generate_borders);
    // At most 256 vertices per axis, so every index fits in 16 bits.
    let max_granularity = 255 - extra_quads_x.max(extra_quads_y);
    let granularity = options.granularity.clamp(1, max_granularity as u32) as i32;
    let quads_per_axis_x = granularity + extra_quads_x;
    let quads_per_axis_y = granularity + extra_quads_y;
    let vertices_per_axis_x = quads_per_axis_x + 1;
    let vertices_per_axis_y = quads_per_axis_y + 1;
    let offset_x = if options.generate_borders { -1 } else { 0 };
    let offset_y = if options.generate_borders || options.extend_to_north_pole { -1 } else { 0 };
    let end_x = granularity + i32::from(options.generate_borders);
    let end_y = granularity + i32::from(options.generate_borders || options.extend_to_south_pole);

    let mut mesh = TileMesh::default();
    mesh.vertices.reserve(vertices_per_axis_x as usize * vertices_per_axis_y as usize);
    for y in offset_y..=end_y {
        for x in offset_x..=end_x {
            let mut vx = x * EXTENT / granularity;
            if x == -1 {
                vx = -EXTENT_STENCIL_BORDER;
            }
            if x == granularity + 1 {
                vx = EXTENT + EXTENT_STENCIL_BORDER;
            }
            let mut vy = y * EXTENT / granularity;
            if y == -1 {
                vy = if options.extend_to_north_pole { i32::from(NORTH_POLE_Y) } else { -EXTENT_STENCIL_BORDER };
            }
            if y == granularity + 1 {
                vy =
                    if options.extend_to_south_pole { i32::from(SOUTH_POLE_Y) } else { EXTENT + EXTENT_STENCIL_BORDER };
            }
            mesh.vertices.push([vx as i16, vy as i16]);
        }
    }

    mesh.triangles.reserve(quads_per_axis_x as usize * quads_per_axis_y as usize * 2);
    for y in 0..quads_per_axis_y {
        for x in 0..quads_per_axis_x {
            let v0 = (x + y * vertices_per_axis_x) as u16;
            let v1 = ((x + 1) + y * vertices_per_axis_x) as u16;
            let v2 = (x + (y + 1) * vertices_per_axis_x) as u16;
            let v3 = ((x + 1) + (y + 1) * vertices_per_axis_x) as u16;
            mesh.triangles.extend([[v0, v2, v1], [v1, v2, v3]]);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::transform::Transform;
    use crate::camera::{CameraLimits, CameraOptions, ConstrainMode};

    /// A globe view 512 pixels square at `zoom` and `pitch` degrees.
    fn view(zoom: f64, pitch: f64) -> View {
        let mut transform = Transform::new(ConstrainMode::HeightOnly);
        transform.resize(mln_style::size::Size::new(512, 512)).unwrap();
        transform.set_projection(mln_style::types::ProjectionDefinition::from_name("vertical-perspective").into());
        let limits = CameraLimits { max_pitch: mln_style::math::deg2rad(89.0), ..*transform.state().limits() };
        transform.set_limits(limits).unwrap();
        transform.jump_to(&CameraOptions { zoom: Some(zoom), pitch: Some(pitch), ..Default::default() });
        transform.view().clone()
    }

    /// A tile's grid splits it as finely as the view's zoom needs for its
    /// chords to keep to the sphere: one cell for a tile of the view's zoom
    /// at street zoom, more for a coarser tile that the view draws larger,
    /// such as a parent that stands in for a tile or an overscaled one,
    /// finer with the pitch, and the whole planet's 128 per axis at zoom 0;
    /// never more than the globe's granularity for tiles.
    #[test]
    fn a_grid_splits_a_tile_as_finely_as_the_view_needs() {
        for (zoom, pitch, tile, expected) in [
            (0.0, 0.0, 0, 128),
            (0.0, 0.0, 3, 16),
            (4.0, 0.0, 4, 32),
            (10.0, 0.0, 10, 4),
            (14.0, 0.0, 14, 1),
            (14.0, 0.0, 13, 2),
            (14.0, 0.0, 10, 16),
            (14.0, 0.0, 6, 32),
            (16.0, 0.0, 16, 1),
            (14.0, 60.0, 14, 2),
            (14.0, 85.0, 14, 4),
            (22.0, 0.0, 10, 32),
        ] {
            assert_eq!(
                expected,
                grid_cells(tile, grid_zoom(&view(zoom, pitch))),
                "zoom {zoom}, pitch {pitch}, tile {tile}"
            );
        }
    }

    /// A granularity past what 16-bit indexes can address is capped to the
    /// largest that fits.
    #[test]
    fn granularity_past_the_index_limit_is_capped() {
        let vertex_count = |options: TileMeshOptions| create_tile_mesh(options).vertices.len();
        let plain = |granularity| TileMeshOptions { granularity, ..TileMeshOptions::default() };
        let bordered =
            |granularity| TileMeshOptions { granularity, generate_borders: true, ..TileMeshOptions::default() };
        assert_eq!(256 * 256, vertex_count(plain(255)));
        for granularity in [256, 50_000, u32::MAX] {
            assert_eq!(256 * 256, vertex_count(plain(granularity)));
            assert_eq!(256 * 256, vertex_count(bordered(granularity)));
        }
    }
}
