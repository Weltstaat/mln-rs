//! A rendered-feature query of a puck, which has no tile: the query's
//! filter takes or drops it, a spatial filter places it where it is, and it
//! comes in the layers' order with the features of tiles.

use mln_builtins::register_builtins;
use mln_engine::RegistryBuilder;
use mln_engine::geo::ScreenCoordinate;
use mln_engine::map::MapMode;
use mln_runtime::{
    AttachOptions, Map, MapOptions, RenderSession, RenderTarget, RenderedQueryGeometry, RenderedQueryOptions, Runtime,
    RuntimeOptions,
};
use mln_style::conversion::{Convertible, Error};
use mln_style::expression::Functions;
use mln_style::filter::convert_filter;
use mln_style::size::Size;

const SIDE: u32 = 256;

/// A puck a degree west of the center of a map at zoom 3.
const PUCK: &str = r#"{"id": "puck", "type": "org.maplibre.location-puck", "paint": {"puck-position": [-1, 0]}}"#;

/// A circle where [`PUCK`] is, of the GeoJSON source `point`.
const CIRCLE: &str = r#"{"id": "circle", "type": "circle", "source": "point", "paint": {"circle-radius": 20}}"#;

/// A static map at zoom 3 whose layers are `layers`, over a GeoJSON source
/// `point` of a point where [`PUCK`] is, and whose session drew a still of
/// it.
fn render_layers(layers: &[&str]) -> (Runtime, Map, RenderSession) {
    let mut builder = RegistryBuilder::new();
    register_builtins(&mut builder).unwrap();
    builder.add_layer_plugin(mln_location_puck::LocationPuckPlugin::new()).unwrap();
    let runtime = Runtime::with_registry(&RuntimeOptions::default(), builder.build()).unwrap();
    let size = Size::new(SIDE, SIDE);
    let options = MapOptions {
        map: mln_engine::map::MapOptions { map_mode: MapMode::Static, size, pixel_ratio: 1.0, ..Default::default() },
        ..Default::default()
    };
    let (map, created) = runtime.create_map(options).unwrap();
    created.wait().unwrap();
    let target = RenderTarget::Offscreen { size, device: Some(render_test::harness_device().unwrap()) };
    let (session, attached) = map.attach(target, AttachOptions::default()).unwrap();
    attached.wait().unwrap();
    let style = format!(
        r#"{{"version": 8, "zoom": 3, "layers": [{}], "sources": {{
            "point": {{"type": "geojson", "data": {{"type": "Point", "coordinates": [-1, 0]}}}}
        }}}}"#,
        layers.join(", ")
    );
    map.set_style_json(style).unwrap().wait().unwrap();
    map.request_still_image().unwrap().wait().expect("a frame");
    (runtime, map, session)
}

/// A static map of [`PUCK`] alone whose session drew a still of it.
fn render() -> (Runtime, Map, RenderSession) {
    render_layers(&[PUCK])
}

/// The ids of the layers of what a query at the puck finds with `filter`.
fn found(session: &RenderSession, filter: &str) -> Vec<String> {
    let json: serde_json::Value = serde_json::from_str(filter).expect("filter JSON");
    let mut error = Error::default();
    let filter = convert_filter(&Convertible::from(&json), &Functions::with_builtins(), &mut error)
        .unwrap_or_else(|| panic!("filter: {}", error.message));
    // Zoom 3 draws a degree 4096 / 360 pixels wide.
    let puck = ScreenCoordinate::new(f64::from(SIDE) / 2.0 - 4096.0 / 360.0, f64::from(SIDE) / 2.0);
    let options = RenderedQueryOptions::new(None, Some(filter));
    let features = session.query_rendered_features(RenderedQueryGeometry::Point(puck), options).unwrap().wait();
    features.unwrap().into_iter().map(|feature| feature.layer).collect()
}

#[test]
fn a_query_finds_the_puck_where_its_filter_takes_it() {
    let (_runtime, _map, session) = render();
    assert_eq!(found(&session, "true"), ["puck"]);
    assert_eq!(found(&session, "false"), Vec::<String>::new());
}

#[test]
fn a_query_finds_the_puck_within_a_polygon_around_it() {
    let (_runtime, _map, session) = render();
    let within = |west: f64, east: f64| {
        let ring = format!("[[{west},-1],[{east},-1],[{east},1],[{west},1],[{west},-1]]");
        format!(r#"["within", {{"type": "Polygon", "coordinates": [{ring}]}}]"#)
    };
    assert_eq!(found(&session, &within(-1.5, -0.5)), ["puck"]);
    assert_eq!(found(&session, &within(0.5, 1.5)), Vec::<String>::new());
}

/// A geographic CRS rotated 90° clockwise from grid-up (so geographic North
/// points along `+X` / screen-right).
struct EastIsNorthProjection;

impl mln_plugin::ProjectionPlugin for EastIsNorthProjection {
    fn desc(&self) -> mln_plugin::ProjectionDesc<'_> {
        mln_plugin::ProjectionDesc::new(
            "test:rotated-90",
            mln_plugin::TileMatrixSet::new(mln_plugin::CrsPoint::new(-90.0, 90.0), 180.0),
            [-90.0, 90.0],
        )
    }

    fn forward(&self, coord: mln_plugin::LatLng) -> Option<mln_plugin::CrsPoint> {
        // Increasing latitude moves +x (right); increasing longitude moves -y (down).
        Some(mln_plugin::CrsPoint::new(coord.latitude, -coord.longitude))
    }

    fn inverse(&self, point: mln_plugin::CrsPoint) -> Option<mln_plugin::LatLng> {
        Some(mln_plugin::LatLng::new(point.x, -point.y))
    }
}

#[test]
fn puck_heading_arrow_follows_local_geographic_north_in_registered_projection() {
    let mut builder = RegistryBuilder::new();
    register_builtins(&mut builder).unwrap();
    builder.add_layer_plugin(mln_location_puck::LocationPuckPlugin::new()).unwrap();
    builder.add_projection_plugin(EastIsNorthProjection).unwrap();
    let runtime = Runtime::with_registry(&RuntimeOptions::default(), builder.build()).unwrap();
    let size = Size::new(SIDE, SIDE);
    let options = MapOptions {
        map: mln_engine::map::MapOptions { map_mode: MapMode::Static, size, pixel_ratio: 1.0, ..Default::default() },
        ..Default::default()
    };
    let (map, created) = runtime.create_map(options).unwrap();
    created.wait().unwrap();
    let target = RenderTarget::Offscreen { size, device: Some(render_test::harness_device().unwrap()) };
    let (session, attached) = map.attach(target, AttachOptions::default()).unwrap();
    attached.wait().unwrap();
    // Large arrow pointing due North (`puck-bearing: 0`) with a tiny disc so
    // only the arrow extends 30 px from center.
    let style = r#"{
        "version": 8,
        "projection": {"type": "test:rotated-90"},
        "center": [0, 0],
        "zoom": 3,
        "sources": {},
        "layers": [{
            "id": "puck",
            "type": "org.maplibre.location-puck",
            "paint": {
                "puck-position": [0, 0],
                "puck-radius": 4,
                "puck-border-width": 0,
                "puck-shadow-radius": 0,
                "puck-accuracy-radius": 0,
                "puck-bearing-visible": true,
                "puck-bearing": 0,
                "puck-bearing-radius": 40
            }
        }]
    }"#;
    map.set_style_json(style.to_owned()).unwrap().wait().unwrap();
    map.request_still_image().unwrap().wait().expect("a frame");

    let hit_at = |x: f64, y: f64| {
        let features = session
            .query_rendered_features(
                RenderedQueryGeometry::Point(ScreenCoordinate::new(x, y)),
                RenderedQueryOptions::new(None, None),
            )
            .unwrap()
            .wait()
            .unwrap();
        !features.is_empty()
    };
    let c = f64::from(SIDE) / 2.0;
    // Geographic North is screen-right (+X) in `EastIsNorthProjection`, so the
    // arrow tip hits 28 px to the right of center, not 28 px above center.
    assert!(hit_at(c + 28.0, c), "expected puck arrow to point toward geographic North (+X)");
    assert!(!hit_at(c, c - 28.0), "puck arrow should not point toward grid-up (-Y)");
}

#[test]
fn a_query_finds_the_puck_in_the_layers_order_with_tile_features() {
    let (_runtime, _map, session) = render_layers(&[CIRCLE, PUCK]);
    assert_eq!(found(&session, "true"), ["puck", "circle"]);
    let (_runtime, _map, session) = render_layers(&[PUCK, CIRCLE]);
    assert_eq!(found(&session, "true"), ["circle", "puck"]);
}
