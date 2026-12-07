/**
 * @file maplibre_native_c/projection.h
 * Convert between coordinates, screen points, and projected meters.
 */

#ifndef MAPLIBRE_NATIVE_C_PROJECTION_H
#define MAPLIBRE_NATIVE_C_PROJECTION_H

#ifndef __cplusplus
#include <stdbool.h>
#endif

#include <stddef.h>
#include <stdint.h>

#include "base.h"
#include "map.h"

#ifdef __cplusplus
extern "C" {
#endif

/** A 2D point in a coordinate reference system's planar coordinates. */
typedef struct mln_crs_point {
  double x;
  double y;
} mln_crs_point;

/**
 * An axis-aligned rectangle in CRS coordinates (`min.x < max.x`,
 * `min.y < max.y`, with `y` growing north/up).
 */
typedef struct mln_crs_bounds {
  mln_crs_point min;
  mln_crs_point max;
} mln_crs_bounds;

/**
 * Creates a projection that converts coordinates as a map does, for one view
 * of it.
 *
 * `view` is the view to convert for, such as a frame result's, or null for the
 * map's current view. A view doesn't record a registered projection: while the
 * map draws in a registered projection, even a non-null `view` converts in that
 * registered projection; otherwise it converts on `view->projection` (Mercator
 * or a globe). Over terrain, coordinates convert on the ground that the map
 * drew. The projection doesn't follow the map, so create a new one after the
 * map's view or terrain changes.
 *
 * Returns:
 * - MLN_STATUS_INVALID_STATE until mln_runtime_create_map() completes with
 *   MLN_STATUS_OK.
 */
MLN_BINDING("execution=snapshot")
MLN_API mln_status mln_map_projection_create(
  mln_map map, const mln_map_view* view MLN_BINDING("nullable=true"),
  mln_map_projection* out_projection MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/** Releases a projection. */
MLN_API void mln_map_projection_release(
  mln_map_projection projection
) MLN_NOEXCEPT;

/** A projection's camera, as mln_map_projection_get_camera() reports it. */
typedef struct mln_map_projection_camera_result {
  uint32_t size;
  mln_camera camera;
} mln_map_projection_camera_result;

/** Reads the projection's camera. */
MLN_API mln_status mln_map_projection_get_camera(
  mln_map_projection projection,
  mln_map_projection_camera_result* out_result MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Moves the projection's camera, without changing the map.
 *
 * Camera fields that `camera` doesn't set keep their values. The style
 * projection stays as the view had it, even at another zoom.
 */
MLN_API mln_status mln_map_projection_set_camera(
  mln_map_projection projection, const mln_camera_options* camera,
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Finds the screen point of a coordinate.
 *
 * The point is in the copy of the world nearest the camera's center. On a
 * globe, a coordinate on the far side also gets a point;
 * mln_map_projection_is_location_occluded() says whether the globe hides it.
 */
MLN_API mln_status mln_map_projection_pixel_for_lat_lng(
  mln_map_projection projection, mln_lat_lng coordinate,
  mln_screen_point* out_point MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Reports whether the globe hides a coordinate from the camera.
 *
 * Mercator hides nothing, so this reports false unless the view's style
 * projection draws a globe.
 */
MLN_API mln_status mln_map_projection_is_location_occluded(
  mln_map_projection projection, mln_lat_lng coordinate,
  bool* out_occluded MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Finds the coordinate at a screen point.
 *
 * The longitude stays between -180 and 180.
 */
MLN_API mln_status mln_map_projection_lat_lng_for_pixel(
  mln_map_projection projection, mln_screen_point point,
  mln_lat_lng* out_coordinate MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Finds the coordinate at a screen point, without wrapping its longitude.
 *
 * The longitude can fall outside -180 to 180, to show which copy of the world
 * the point is in.
 */
MLN_API mln_status mln_map_projection_lat_lng_for_pixel_unwrapped(
  mln_map_projection projection, mln_screen_point point,
  mln_lat_lng* out_coordinate MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Finds the screen points of several coordinates, as
 * mln_map_projection_pixel_for_lat_lng() does.
 *
 * Lifetimes:
 * `out_points` must have room for `coordinate_count` points.
 */
MLN_API mln_status mln_map_projection_pixels_for_lat_lngs(
  mln_map_projection projection,
  const mln_lat_lng* coordinates MLN_BINDING("length=coordinate_count"),
  size_t coordinate_count,
  mln_screen_point* out_points
    MLN_BINDING("direction=out;length=coordinate_count"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Finds the coordinates at several screen points, as
 * mln_map_projection_lat_lng_for_pixel() does.
 *
 * Lifetimes:
 * `out_coordinates` must have room for `point_count` coordinates.
 */
MLN_API mln_status mln_map_projection_lat_lngs_for_pixels(
  mln_map_projection projection,
  const mln_screen_point* points MLN_BINDING("length=point_count"),
  size_t point_count,
  mln_lat_lng* out_coordinates MLN_BINDING("direction=out;length=point_count"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Finds the coordinates at several screen points, as
 * mln_map_projection_lat_lng_for_pixel_unwrapped() does.
 *
 * Lifetimes:
 * `out_coordinates` must have room for `point_count` coordinates.
 */
MLN_API mln_status mln_map_projection_lat_lngs_for_pixels_unwrapped(
  mln_map_projection projection,
  const mln_screen_point* points MLN_BINDING("length=point_count"),
  size_t point_count,
  mln_lat_lng* out_coordinates MLN_BINDING("direction=out;length=point_count"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/** The height of the ground at a coordinate. */
typedef struct mln_map_projection_terrain_elevation_result {
  uint32_t size;
  /** Whether the map drew terrain at the coordinate. */
  bool has_elevation;
  /**
   * Meters above sea level, with the terrain's exaggeration. 0 without
   * `has_elevation`.
   */
  double elevation_meters;
} mln_map_projection_terrain_elevation_result;

/** Reads the height of the terrain that the map drew at a coordinate. */
MLN_API mln_status mln_map_projection_get_terrain_elevation(
  mln_map_projection projection, mln_lat_lng coordinate,
  mln_map_projection_terrain_elevation_result* out_result
    MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Computes how many meters one screen pixel covers at `coordinate`, at the
 * projection's zoom.
 *
 * The result ignores the camera's pitch.
 *
 * When the map's style projection is a registered one, such as `EPSG:3413` or
 * `identity`, a pixel can cover more meters in one direction than in another.
 * The result is then the meters that a pixel covers from left to right on the
 * screen at `coordinate`, which a scale bar or an accuracy circle there
 * measures with.
 */
MLN_API mln_status mln_map_projection_meters_per_pixel_at(
  mln_map_projection projection, mln_lat_lng coordinate,
  double* out_meters_per_pixel MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Reports whether the projection represents geographic coordinates with a
 * meaningful North direction (true on Mercator, the globe, and geographic
 * registered projections; false on non-geographic planes such as floor plans).
 */
MLN_API mln_status mln_map_projection_is_geographic(
  mln_map_projection projection,
  bool* out_is_geographic MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * A North direction result, as mln_map_projection_get_north_direction() and
 * mln_map_projection_north_direction_at*() report it.
 */
typedef struct mln_map_projection_north_direction_result {
  uint32_t size;
  mln_north_direction direction;
} mln_map_projection_north_direction_result;

/**
 * Finds where true geographic North points on screen at the projection's
 * camera center, ignoring pitch perspective.
 */
MLN_API mln_status mln_map_projection_get_north_direction(
  mln_map_projection projection,
  mln_map_projection_north_direction_result* out_result
    MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Finds where true geographic North points on screen at `coordinate`, ignoring
 * pitch perspective.
 */
MLN_API mln_status mln_map_projection_north_direction_at(
  mln_map_projection projection, mln_lat_lng coordinate,
  mln_map_projection_north_direction_result* out_result
    MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * Finds where true geographic North points on screen at `point`, ignoring
 * pitch perspective.
 */
MLN_API mln_status mln_map_projection_north_direction_at_pixel(
  mln_map_projection projection, mln_screen_point point,
  mln_map_projection_north_direction_result* out_result
    MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/**
 * A bearing result, as mln_map_projection_bearing_for_heading_at() reports it.
 */
typedef struct mln_map_projection_bearing_result {
  uint32_t size;
  /** Whether a bearing is defined at the queried coordinate. */
  bool has_bearing;
  /**
   * Camera bearing in degrees clockwise in (-180, 180] that aligns the
   * requested geographic heading with the map's up axis. 0 without
   * `has_bearing`.
   */
  double bearing;
} mln_map_projection_bearing_result;

/**
 * Computes the camera `bearing` (degrees clockwise in (-180, 180]) that aligns
 * geographic `heading_degrees` (degrees clockwise from true North) with the
 * map's up axis at `coordinate`.
 *
 * Pass `0.0` to align true North with map-up (for example, when resetting a
 * compass), or a course heading for heading-up navigation. Reports
 * `has_bearing = false` on non-geographic projections, at either pole, or
 * outside the projection's domain.
 */
MLN_API mln_status mln_map_projection_bearing_for_heading_at(
  mln_map_projection projection, mln_lat_lng coordinate, double heading_degrees,
  mln_map_projection_bearing_result* out_result MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/** Converts a coordinate to meters in the Web Mercator projection. */
MLN_API mln_status mln_projected_meters_for_lat_lng(
  mln_lat_lng coordinate,
  mln_projected_meters* out_meters MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

/** Converts meters in the Web Mercator projection to a coordinate. */
MLN_API mln_status mln_lat_lng_for_projected_meters(
  mln_projected_meters meters,
  mln_lat_lng* out_coordinate MLN_BINDING("direction=out"),
  mln_diagnostic* out_diagnostic
) MLN_NOEXCEPT;

#ifdef __cplusplus
}
#endif

#endif  // MAPLIBRE_NATIVE_C_PROJECTION_H
