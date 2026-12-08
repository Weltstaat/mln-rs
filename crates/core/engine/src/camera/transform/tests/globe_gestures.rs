//! Gestures on the globe: turntable and trackball drags, momentum, flings,
//! anchored zooms, low-zoom orientation constraints, and space/roll handling.

use approx::assert_abs_diff_eq;
use mln_style::constants::LATITUDE_MAX;

use super::*;
use crate::camera::{
    AxisElasticity, BearingLimit, CameraDelta, CameraElasticity, DistanceTaper, GesturePhase, GlobePanMode,
};

fn default_elasticity() -> CameraElasticity {
    CameraElasticity { bearing: Some(AxisElasticity::BEARING), pitch: Some(AxisElasticity::PITCH) }
}

fn enable_tapered_pitch(transform: &mut Transform, taper: DistanceTaper) {
    limit(transform, |limits| {
        limits.max_pitch = MaxPitch::Tapered { max: limits.max_pitch.max(), taper };
    })
    .unwrap();
}

#[test]
fn unanchored_turntable_move_by_preserves_planet_size_and_polar_axis() {
    let mut transform = globe(ll(30.0, 20.0), 3.0, 0.0, 0.0);
    // Horizontal move rotates strictly about the polar axis (constant latitude).
    transform.move_by(&sc(60.0, 0.0), &AnimationOptions::default()).unwrap();
    assert_abs_diff_eq!(30.0, transform.view().center(WrapMode::Wrapped).latitude(), epsilon = 1e-9);
    assert!(transform.view().center(WrapMode::Wrapped).longitude() < 20.0);
    assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(transform.view().angle()), epsilon = 1e-9);

    // Vertical move travels strictly along the meridian (constant longitude),
    // adjusting zoom to keep the planet's apparent size.
    let lng_before = transform.view().center(WrapMode::Wrapped).longitude();
    let zoom_before = transform.view().zoom();
    transform.move_by(&sc(0.0, 50.0), &AnimationOptions::default()).unwrap();
    let lat_after = transform.view().center(WrapMode::Wrapped).latitude();
    assert!(lat_after > 30.0);
    assert_abs_diff_eq!(lng_before, transform.view().center(WrapMode::Wrapped).longitude(), epsilon = 1e-9);
    assert_abs_diff_eq!(
        zoom_before + VerticalPerspectiveProjection::zoom_adjustment(30.0, lat_after),
        transform.view().zoom(),
        epsilon = 1e-6
    );
}

#[test]
fn anchored_zoom_keeps_the_anchor_in_place() {
    let mut transform = globe(ll(30.0, 15.0), 3.0, 0.0, 0.0);
    let anchor = sc(250.0, 180.0);
    let anchor_lat_lng = transform.screen_coordinate_to_lat_lng(&anchor, WrapMode::Wrapped).unwrap();
    transform.jump_to(&CameraOptions { zoom: Some(4.5), anchor: Some(anchor), ..Default::default() });
    assert_ne!(30.0, transform.view().center(WrapMode::Wrapped).latitude());
    let after = transform.lat_lng_to_screen_coordinate(&anchor_lat_lng);
    assert_abs_diff_eq!(anchor.x, after.x, epsilon = 0.5);
    assert_abs_diff_eq!(anchor.y, after.y, epsilon = 0.5);
}

#[test]
fn zooming_out_around_an_anchor_near_the_horizon_stays_continuous() {
    let mut transform = globe(ll(48.0, 10.0), 6.0, 0.0, 0.0);
    let anchor = sc(600.0, 200.0);
    let mut last_radius = globe_radius(transform.state());
    let mut last_center = transform.view().center(WrapMode::Wrapped);
    for i in 1..=60 {
        transform.ease_to(
            &CameraOptions { zoom: Some(6.0 - f64::from(i) * 0.1), anchor: Some(anchor), ..Default::default() },
            &AnimationOptions::default(),
        );
        if i % 3 == 0 {
            transform.move_by(&sc(-7.0, 4.0), &AnimationOptions::default()).unwrap();
        }
        let radius = globe_radius(transform.state());
        let center = transform.view().center(WrapMode::Wrapped);
        assert!(radius <= last_radius * 1.005, "step {i}");
        assert!((center.latitude() - last_center.latitude()).abs() < 5.0, "step {i}");
        last_radius = radius;
        last_center = center;
    }
}

#[test]
fn animated_zoom_around_a_point_near_the_limb_moves_like_a_jump() {
    let anchor = sc(256.0 + 159.0, 256.0);
    let mut jumped = square_globe(ll(0.0, 0.0), 1.0);
    jumped.jump_to(&CameraOptions { zoom: Some(2.0), anchor: Some(anchor), ..Default::default() });
    let jump_move = jumped.view().center(WrapMode::Wrapped).longitude();
    assert!(jump_move > 1.0, "{jump_move}");

    let mut animated = square_globe(ll(0.0, 0.0), 1.0);
    let start = start_clock(&mut animated);
    animated.ease_to(&CameraOptions { zoom: Some(2.0), anchor: Some(anchor), ..Default::default() }, &linear_second());
    for frame in 1..=10 {
        run_to(&mut animated, start, f64::from(frame) / 10.0);
    }
    assert_abs_diff_eq!(2.0, animated.view().zoom(), epsilon = 1e-9);
    let animated_move = animated.view().center(WrapMode::Wrapped).longitude();
    assert!(animated_move > 0.75 * jump_move, "{animated_move} {jump_move}");
    assert!(animated_move < 1.25 * jump_move, "{animated_move} {jump_move}");
}

#[test]
fn animations_around_an_anchor_end_like_a_jump() {
    let anchor = sc(256.0, 256.0 - 150.0);
    for rotate in [false, true] {
        let change = if rotate {
            CameraOptions { bearing: Some(60.0), anchor: Some(anchor), ..Default::default() }
        } else {
            CameraOptions { zoom: Some(4.0), anchor: Some(anchor), ..Default::default() }
        };
        let mut jumped = square_globe(ll(45.0, 0.0), 3.0);
        jumped.jump_to(&change);
        assert!((jumped.view().center(WrapMode::Wrapped).latitude() - 45.0).abs() > 0.5);

        let mut animated = square_globe(ll(45.0, 0.0), 3.0);
        let start = start_clock(&mut animated);
        animated.ease_to(&change, &linear_second());
        for frame in 1..=10 {
            run_to(&mut animated, start, f64::from(frame) / 10.0);
        }
        assert_abs_diff_eq!(
            jumped.view().center(WrapMode::Wrapped).latitude(),
            animated.view().center(WrapMode::Wrapped).latitude(),
            epsilon = 1e-6
        );
        assert_abs_diff_eq!(
            jumped.view().center(WrapMode::Wrapped).longitude(),
            animated.view().center(WrapMode::Wrapped).longitude(),
            epsilon = 1e-6
        );
        assert_abs_diff_eq!(jumped.view().zoom(), animated.view().zoom(), epsilon = 1e-6);
    }
}

#[test]
fn globe_fling_toward_a_pole_stays_on_its_meridian() {
    for zoom in [1.5, 3.0] {
        let mut transform = globe(ll(60.0, 10.0), zoom, 0.0, 0.0);
        let start = start_clock(&mut transform);
        transform.move_by(&sc(0.0, 3000.0), &linear_second()).unwrap();
        let mut latitude = 60.0;
        for frame in 1..=20 {
            transform.update_transitions(Some(start + Duration::from_millis(50 * frame)));
            assert_abs_diff_eq!(10.0, transform.view().center(WrapMode::Wrapped).longitude(), epsilon = 1e-9);
            assert!(transform.view().center(WrapMode::Wrapped).latitude() >= latitude - 1e-9, "frame {frame}");
            latitude = transform.view().center(WrapMode::Wrapped).latitude();
        }
        if zoom < 2.0 {
            assert_abs_diff_eq!(90.0, latitude, epsilon = 1e-6);
        } else {
            assert!(latitude > LATITUDE_MAX && latitude < 90.0, "{latitude}");
        }
    }
}

#[test]
fn globe_fling_stops_short_of_half_a_turn() {
    let mut transform = globe(ll(0.0, 0.0), 0.5, 0.0, 0.0);
    let start = start_clock(&mut transform);
    transform.move_by(&sc(-5000.0, 0.0), &linear_second()).unwrap();
    let mut longitude = 0.0;
    for frame in 1..=20 {
        transform.update_transitions(Some(start + Duration::from_millis(50 * frame)));
        assert!(transform.view().center(WrapMode::Unwrapped).longitude() >= longitude - 1e-9, "frame {frame}");
        longitude = transform.view().center(WrapMode::Unwrapped).longitude();
    }
    assert_abs_diff_eq!(179.5, longitude, epsilon = 1e-9);
    assert_abs_diff_eq!(0.0, transform.view().center(WrapMode::Wrapped).latitude(), epsilon = 1e-9);
}

#[test]
fn turntable_momentum_and_space_drag_rotate_about_polar_axis() {
    // At whole-planet zoom with bearing 0, drags in outer space and horizontal
    // momentum turn purely around the polar axis (constant latitude, zero
    // equatorial drift), and vertical momentum travels purely along the meridian.
    let mut transform = globe(ll(35.0, 10.0), 0.8, 0.0, 0.0);
    let mut cursor = sc(20.0, 20.0);
    for _ in 0..10 {
        cursor.x += 12.0;
        transform.move_by_with_anchor(&sc(12.0, 0.0), Some(cursor), &AnimationOptions::default()).unwrap();
        assert_abs_diff_eq!(35.0, transform.view().center(WrapMode::Wrapped).latitude(), epsilon = 1e-9);
        assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(transform.view().angle()), epsilon = 1e-9);
    }
    let lng_after_drag = transform.view().center(WrapMode::Unwrapped).longitude();
    assert!(lng_after_drag < 10.0);

    // Release with horizontal momentum: latitude still stays strictly at 35°N.
    let start = start_clock(&mut transform);
    let momentum = CameraMomentum {
        pan: Some(MomentumGlide { velocity: sc(1500.0, 0.0), decay: MomentumDecay::PAN }),
        pan_anchor: Some(sc(400.0, 300.0)),
        ..Default::default()
    };
    transform.start_momentum(&momentum, &AnimationOptions::default());
    for frame in 1..=70 {
        transform.update_transitions(Some(start + Duration::from_millis(16 * frame)));
        assert_abs_diff_eq!(35.0, transform.view().center(WrapMode::Wrapped).latitude(), epsilon = 1e-9);
        assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(transform.view().angle()), epsilon = 1e-9);
    }
    assert!(transform.view().center(WrapMode::Unwrapped).longitude() < lng_after_drag - 20.0);
}

#[test]
fn turntable_drag_over_pole_stops_cleanly_and_side_drag_spins_polar_axis() {
    let mut transform = sized(640, 480);
    transform.set_projection(ProjectionDefinition::from_name("vertical-perspective").into());
    transform.jump_to(&CameraOptions { center: Some(ll(70.0, -100.0)), zoom: Some(1.0), ..Default::default() });
    for _ in 0..40 {
        transform.move_by_with_anchor(&sc(0.0, 8.0), Some(sc(320.0, 240.0)), &AnimationOptions::default()).unwrap();
    }
    assert_eq!(90.0, transform.view().center(WrapMode::Wrapped).latitude());
    assert_abs_diff_eq!(-100.0, transform.view().center(WrapMode::Wrapped).longitude(), epsilon = 1e-6);

    // Sideways drag right at the pole keeps latitude on the pole and spins
    // steadily around the polar axis (no dial instability).
    for _ in 0..20 {
        transform.move_by_with_anchor(&sc(6.0, 0.0), Some(sc(380.0, 240.0)), &AnimationOptions::default()).unwrap();
        assert_eq!(90.0, transform.view().center(WrapMode::Wrapped).latitude());
    }
    assert!(transform.view().center(WrapMode::Unwrapped).longitude() < -110.0);
}

#[test]
fn turntable_respects_programmatic_roll() {
    // At bearing 0 and roll 90°, screen-right aligns with unrolled screen-down
    // (increasing latitude) and screen-down aligns with unrolled screen-left
    // (increasing longitude).
    let mut transform = globe(ll(20.0, 10.0), 1.5, 0.0, 0.0);
    transform.jump_to(&CameraOptions { roll: Some(90.0), ..Default::default() });
    transform.move_by(&sc(40.0, 0.0), &AnimationOptions::default()).unwrap();
    assert!(transform.view().center(WrapMode::Wrapped).latitude() > 25.0);
    assert_abs_diff_eq!(10.0, transform.view().center(WrapMode::Wrapped).longitude(), epsilon = 1e-6);
}

#[test]
fn turntable_drag_holds_its_location_at_regional_zoom_until_the_camera_moves() {
    let mut transform = globe(ll(30.0, 20.0), 5.0, 0.0, 0.0);
    let slip = |transform: &Transform, location: &LatLng, cursor: &ScreenCoordinate| {
        let point = transform.lat_lng_to_screen_coordinate(location);
        (point.x - cursor.x).hypot(point.y - cursor.y)
    };
    let mut cursor = sc(300.0, 200.0);
    let grabbed = transform.screen_coordinate_to_lat_lng(&cursor, WrapMode::Unwrapped).unwrap();
    for _ in 0..30 {
        cursor = sc(cursor.x + 5.0, cursor.y + 3.0);
        transform.move_by_with_anchor(&sc(5.0, 3.0), Some(cursor), &AnimationOptions::default()).unwrap();
        assert!(slip(&transform, &grabbed, &cursor) < 1e-5);
    }

    transform.jump_to(&CameraOptions { center: Some(ll(10.0, 60.0)), ..Default::default() });
    let regrabbed = transform.screen_coordinate_to_lat_lng(&cursor, WrapMode::Unwrapped).unwrap();
    for _ in 0..10 {
        cursor = sc(cursor.x - 5.0, cursor.y);
        transform.move_by_with_anchor(&sc(-5.0, 0.0), Some(cursor), &AnimationOptions::default()).unwrap();
        assert!(slip(&transform, &regrabbed, &cursor) < 1e-5);
    }
    assert!(slip(&transform, &grabbed, &cursor) > 50.0);
}

#[test]
fn trackball_drag_keeps_the_location_under_the_cursor_over_the_pole() {
    for mode in [GlobePanMode::Trackball, GlobePanMode::Turntable] {
        let mut transform = globe(ll(80.0, -100.0), 1.0, 0.0, 0.0);
        let mut cursor = sc(400.0, 220.0);
        let mut max_slip = 0.0;
        for _ in 0..40 {
            let grabbed = transform.screen_coordinate_to_lat_lng(&cursor, WrapMode::Wrapped).unwrap();
            cursor.y += 8.0;
            transform.move_by_with_mode(&sc(0.0, 8.0), Some(cursor), mode, &AnimationOptions::default()).unwrap();
            let point = transform.lat_lng_to_screen_coordinate(&grabbed);
            max_slip = f64::max(max_slip, (point.x - cursor.x).hypot(point.y - cursor.y));
        }
        if mode == GlobePanMode::Trackball {
            assert!(max_slip < 1e-5, "{max_slip}");
            assert_abs_diff_eq!(80.0, transform.view().center(WrapMode::Wrapped).longitude(), epsilon = 1e-6);
            assert_abs_diff_eq!(180.0, mln_style::math::rad2deg(transform.view().angle()).abs(), epsilon = 1e-6);
        } else {
            assert!(max_slip > 4.0, "{max_slip}");
            assert_eq!(90.0, transform.view().center(WrapMode::Wrapped).latitude());
            assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(transform.view().angle()), epsilon = 1e-9);
        }
    }
}

#[test]
fn trackball_space_drag_stays_continuous_across_limb_and_far_from_planet() {
    let mut transform = globe(ll(20.0, 10.0), 0.5, 0.0, 0.0);
    // Start well outside the planet in empty space (top-left corner of 800x600).
    let mut cursor = sc(20.0, 20.0);
    let start_vec = VerticalPerspectiveProjection::surface_vector(&transform.view().center(WrapMode::Wrapped));
    let mut prev_vec = start_vec;
    for _ in 0..10 {
        cursor.x += 12.0;
        transform
            .move_by_with_mode(&sc(12.0, 0.0), Some(cursor), GlobePanMode::Trackball, &AnimationOptions::default())
            .unwrap();
        let vec = VerticalPerspectiveProjection::surface_vector(&transform.view().center(WrapMode::Wrapped));
        let step_angle = prev_vec.dot(vec).clamp(-1.0, 1.0).acos();
        assert!(step_angle > 0.01 && step_angle < 0.25, "space drag step {step_angle}");
        prev_vec = vec;
    }
    assert!(start_vec.dot(prev_vec).clamp(-1.0, 1.0).acos() > 0.2);
}

#[test]
fn trackball_momentum_is_frame_rate_independent_and_carries_over_pole() {
    // Run the same off-center trackball flick in 1 frame vs 70 frames.
    let run = |frames: u64| {
        let mut transform = globe(ll(70.0, -100.0), 1.0, 0.0, 0.0);
        let start = start_clock(&mut transform);
        let momentum = CameraMomentum {
            pan: Some(MomentumGlide { velocity: sc(200.0, 1800.0), decay: MomentumDecay::PAN }),
            pan_anchor: Some(sc(460.0, 280.0)),
            ..Default::default()
        };
        transform
            .apply_camera_delta(&CameraDelta {
                globe_pan_mode: GlobePanMode::Trackball,
                phase: GesturePhase::Begin,
                ..Default::default()
            })
            .unwrap();
        transform
            .apply_camera_delta(&CameraDelta {
                globe_pan_mode: GlobePanMode::Trackball,
                momentum: Some(momentum),
                phase: GesturePhase::End,
                ..Default::default()
            })
            .unwrap();
        for frame in 1..=frames {
            transform.update_transitions(Some(start + Duration::from_millis(2000 * frame / frames)));
        }
        (transform.view().center(WrapMode::Wrapped), mln_style::math::rad2deg(-transform.view().angle()))
    };
    let (c_one, b_one) = run(1);
    let (c_many, b_many) = run(70);
    assert_abs_diff_eq!(c_one.latitude(), c_many.latitude(), epsilon = 1e-6);
    assert_abs_diff_eq!(
        0.0,
        VerticalPerspectiveProjection::difference_of_angles_degrees(c_one.longitude(), c_many.longitude()),
        epsilon = 1e-6
    );
    assert_abs_diff_eq!(
        0.0,
        VerticalPerspectiveProjection::difference_of_angles_degrees(b_one, b_many),
        epsilon = 1e-6
    );
    // Carried over the pole: bearing swung past 90°.
    assert!(b_many.abs() > 90.0, "bearing={b_many}");
}

#[test]
fn trackball_zoom_around_the_pole_keeps_the_views_orientation() {
    for mode in [GlobePanMode::Trackball, GlobePanMode::Turntable] {
        let mut transform = globe(ll(89.0, 0.0), 1.0, 0.0, 0.0);
        let anchor = sc(520.0, 220.0);
        let location = transform.screen_coordinate_to_lat_lng(&anchor, WrapMode::Wrapped).unwrap();
        let beside = transform.screen_coordinate_to_lat_lng(&sc(anchor.x + 20.0, anchor.y), WrapMode::Wrapped).unwrap();
        transform
            .apply_camera_delta(&CameraDelta {
                scale: Some(2.0_f64.powf(0.6)),
                anchor: Some(anchor),
                globe_pan_mode: mode,
                phase: GesturePhase::Begin,
                ..Default::default()
            })
            .unwrap();
        let point = transform.lat_lng_to_screen_coordinate(&location);
        let beside_point = transform.lat_lng_to_screen_coordinate(&beside);
        let turn = mln_style::math::rad2deg((beside_point.y - point.y).atan2(beside_point.x - point.x));
        if mode == GlobePanMode::Trackball {
            assert_abs_diff_eq!(anchor.x, point.x, epsilon = 1e-6);
            assert_abs_diff_eq!(anchor.y, point.y, epsilon = 1e-6);
            assert_abs_diff_eq!(0.0, turn, epsilon = 0.5);
        } else {
            assert!(turn.abs() > 10.0, "{turn}");
        }
    }
}

#[test]
fn trackball_fling_carries_on_over_the_pole() {
    for mode in [GlobePanMode::Trackball, GlobePanMode::Turntable] {
        let mut transform = globe(ll(85.0, -100.0), 1.0, 0.0, 0.0);
        let start = VerticalPerspectiveProjection::surface_vector(&transform.view().center(WrapMode::Wrapped));
        let begin = start_clock(&mut transform);
        transform.move_by_with_mode(&sc(0.0, 400.0), None, mode, &linear_second()).unwrap();
        let mut previous = 0.0;
        for frame in 1..=20 {
            transform.update_transitions(Some(begin + Duration::from_millis(50 * frame)));
            let center = VerticalPerspectiveProjection::surface_vector(&transform.view().center(WrapMode::Wrapped));
            let distance = start.dot(center).clamp(-1.0, 1.0).acos();
            assert!(distance >= previous - 1e-9, "frame {frame}");
            previous = distance;
        }
        if mode == GlobePanMode::Trackball {
            assert!(transform.view().center(WrapMode::Wrapped).latitude() < 85.0);
            assert_abs_diff_eq!(80.0, transform.view().center(WrapMode::Wrapped).longitude(), epsilon = 1e-6);
            assert_abs_diff_eq!(180.0, mln_style::math::rad2deg(transform.view().angle()).abs(), epsilon = 1e-6);
        } else {
            assert_eq!(90.0, transform.view().center(WrapMode::Wrapped).latitude());
            assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(transform.view().angle()), epsilon = 1e-9);
        }
    }
}

#[test]
fn low_zoom_pitch_flattening_levels_camera_on_both_projections() {
    for is_globe in [true, false] {
        let mut transform = if is_globe {
            globe(ll(40.0, -74.0), 11.0, 0.0, 55.0)
        } else {
            let mut t = sized(800, 600);
            t.jump_to(&CameraOptions {
                center: Some(ll(40.0, -74.0)),
                zoom: Some(11.0),
                pitch: Some(55.0),
                ..Default::default()
            });
            t
        };
        enable_tapered_pitch(&mut transform, DistanceTaper::DEFAULT_PITCH);
        // Still well zoomed in (< 50 km camera distance): pitch stays intact.
        assert_abs_diff_eq!(55.0, mln_style::math::rad2deg(transform.view().pitch()), epsilon = 1e-6);

        // Zooming out monotonically flattens pitch smoothly to 0° by 2,000 km.
        let mut prev_pitch = 55.0;
        for step in 1..=16 {
            let z = 11.0 - f64::from(step) * 0.5;
            transform.jump_to(&CameraOptions { zoom: Some(z), ..Default::default() });
            let pitch = mln_style::math::rad2deg(transform.view().pitch());
            assert!(pitch <= prev_pitch + 1e-9, "globe={is_globe} step {step}: {pitch} > {prev_pitch}");
            prev_pitch = pitch;
        }
        assert_abs_diff_eq!(0.0, prev_pitch, epsilon = 1e-6);

        // Pitching at low zoom is held at 0°.
        transform.jump_to(&CameraOptions { pitch: Some(40.0), ..Default::default() });
        assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(transform.view().pitch()), epsilon = 1e-6);
    }
}

#[test]
fn low_zoom_north_up_rubberbands_and_springs_back_on_both_projections() {
    for is_globe in [true, false] {
        let start = Instant::now();
        let mut transform = if is_globe {
            globe(ll(40.0, -74.0), 6.0, 60.0, 0.0)
        } else {
            let mut t = sized(800, 600);
            t.jump_to(&CameraOptions {
                center: Some(ll(40.0, -74.0)),
                zoom: Some(6.0),
                bearing: Some(60.0),
                ..Default::default()
            });
            t
        };
        transform.update_transitions(Some(start));
        limit(&mut transform, |limits| limits.bearing = BearingLimit::DEFAULT_NORTH_UP).unwrap();
        // At z=6.0 (~840 km < 2,000 km), bearing stays intact.
        assert_abs_diff_eq!(60.0, mln_style::math::rad2deg(-transform.view().angle()), epsilon = 1e-6);

        // Zooming out past 2,000 km via a gesture starts a smooth ease to 0° over 500ms.
        let elasticity = default_elasticity();
        transform
            .apply_camera_delta(&CameraDelta {
                scale: Some(0.25), // z=6 -> z=4 (~3,370 km > 2,000 km)
                elasticity,
                phase: GesturePhase::Update,
                ..Default::default()
            })
            .unwrap();
        transform.update_transitions(Some(start + Duration::from_millis(200)));
        let mid_bearing = mln_style::math::rad2deg(-transform.view().angle());
        assert!(
            mid_bearing > 1.0 && mid_bearing < 59.0,
            "globe={is_globe}: expected smooth north ease, got {mid_bearing}"
        );
        transform.update_transitions(Some(start + Duration::from_millis(600)));
        assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(-transform.view().angle()), epsilon = 1e-6);

        // Twisting bearing while past the threshold rubber-bands elastically
        // (capped under 15°) and springs smoothly back to 0° on release.
        transform
            .apply_camera_delta(&CameraDelta { elasticity, phase: GesturePhase::Begin, ..Default::default() })
            .unwrap();
        for _ in 0..9 {
            transform
                .apply_camera_delta(&CameraDelta {
                    bearing: Some(10.0),
                    elasticity,
                    phase: GesturePhase::Update,
                    ..Default::default()
                })
                .unwrap();
        }
        let twisted = mln_style::math::rad2deg(-transform.view().angle());
        assert!(twisted > 6.0 && twisted < 15.0, "globe={is_globe}: expected rubber-band yield, got {twisted}");

        transform
            .apply_camera_delta(&CameraDelta { elasticity, phase: GesturePhase::End, ..Default::default() })
            .unwrap();
        transform.update_transitions(Some(start + Duration::from_millis(1200)));
        assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(-transform.view().angle()), epsilon = 1e-6);
    }
}

#[test]
fn distance_taper_is_latitude_invariant_and_applies_live() {
    // At 60°N, cos(60°) = 0.5, so z - 1.0 has the exact same camera-to-center
    // distance in meters as z at the equator.
    let mut eq = globe(ll(0.0, 0.0), 7.0, 0.0, 55.0);
    let mut north = globe(ll(60.0, 0.0), 6.0, 0.0, 55.0);
    let eq_dist = eq.view().camera_distance_meters();
    let north_dist = north.view().camera_distance_meters();
    assert_abs_diff_eq!(eq_dist, north_dist, epsilon = 1e-3);

    enable_tapered_pitch(&mut eq, DistanceTaper::DEFAULT_PITCH);
    enable_tapered_pitch(&mut north, DistanceTaper::DEFAULT_PITCH);
    eq.jump_to(&CameraOptions::default());
    north.jump_to(&CameraOptions::default());
    // Applying the taper caps the existing pitch identically at both latitudes.
    let eq_pitch = mln_style::math::rad2deg(eq.view().pitch());
    let north_pitch = mln_style::math::rad2deg(north.view().pitch());
    assert!(eq_pitch > 5.0 && eq_pitch < 55.0, "expected partial pitch cap, got {eq_pitch}");
    assert_abs_diff_eq!(eq_pitch, north_pitch, epsilon = 1e-6);

    // Log-distance geometric midpoint of a linear taper evaluates to 0.5, and
    // invalid tapers degrade safely to 1.0 without panicking.
    let linear = DistanceTaper { start_distance: 100_000.0, end_distance: 10_000_000.0, easing: [0.0, 0.0, 1.0, 1.0] };
    assert_abs_diff_eq!(linear.factor(1_000_000.0), 0.5, epsilon = 1e-5);
    let invalid = DistanceTaper { start_distance: 0.0, end_distance: 1_000.0, easing: DistanceTaper::EASE_IN_OUT };
    assert!(!invalid.is_valid());
    assert_abs_diff_eq!(invalid.factor(500.0), 1.0, epsilon = 1e-9);
}

#[test]
fn globe_rotate_with_space_anchor_pivots_about_center() {
    let mut transform = globe(ll(25.0, 10.0), 0.5, 0.0, 0.0);
    // Corner of 800x600 misses the globe at z=0.5.
    let space = sc(10.0, 10.0);
    transform.jump_to(&CameraOptions { bearing: Some(45.0), anchor: Some(space), ..Default::default() });
    assert_abs_diff_eq!(25.0, transform.view().center(WrapMode::Wrapped).latitude(), epsilon = 1e-6);
    assert_abs_diff_eq!(10.0, transform.view().center(WrapMode::Wrapped).longitude(), epsilon = 1e-6);
    assert_abs_diff_eq!(45.0, mln_style::math::rad2deg(-transform.view().angle()), epsilon = 1e-6);
}

#[test]
fn trackball_circle_pan_returns_to_starting_camera_without_holonomy_spin() {
    let mut transform = globe(ll(25.0, 10.0), 1.5, 20.0, 0.0);
    let start_center = transform.view().center(WrapMode::Wrapped);
    let start_bearing = mln_style::math::rad2deg(-transform.view().angle());

    // Drag in a closed circle on the globe and return to the exact start point.
    let cx = 400.0;
    let cy = 300.0;
    let r = 120.0;
    let steps = 48;
    let mut prev = sc(cx + r, cy);
    for i in 1..=steps {
        let theta = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(steps);
        let next = sc(cx + r * theta.cos(), cy + r * theta.sin());
        let offset = sc(next.x - prev.x, next.y - prev.y);
        transform
            .move_by_with_mode(&offset, Some(next), GlobePanMode::Trackball, &AnimationOptions::default())
            .unwrap();
        prev = next;
    }

    let end_center = transform.view().center(WrapMode::Wrapped);
    let end_bearing = mln_style::math::rad2deg(-transform.view().angle());
    assert_abs_diff_eq!(start_center.latitude(), end_center.latitude(), epsilon = 1e-6);
    assert_abs_diff_eq!(start_center.longitude(), end_center.longitude(), epsilon = 1e-6);
    assert_abs_diff_eq!(start_bearing, end_bearing, epsilon = 1e-6);
}

#[test]
fn globe_rotate_near_rim_stays_smooth_without_vibration() {
    for mode in [GlobePanMode::Turntable, GlobePanMode::Trackball] {
        let mut transform = globe(ll(52.37, 4.89), 1.5, 0.0, 0.0);
        let start_center = transform.view().center(WrapMode::Wrapped);
        let start_zoom = transform.view().zoom();

        // Point near the globe's right rim on an 800x600 viewport (where the
        // globe radius is ~377px at 52°N, z=1.5).
        let rim = sc(660.0, 300.0);
        let mut prev_center = start_center;
        for step in 1..=45 {
            let phase = if step == 1 { GesturePhase::Begin } else { GesturePhase::Update };
            transform
                .apply_camera_delta(&CameraDelta {
                    bearing: Some(2.0),
                    anchor: Some(rim),
                    globe_pan_mode: mode,
                    phase,
                    ..Default::default()
                })
                .unwrap();
            let cur = transform.view().center(WrapMode::Wrapped);
            let jump = (cur.latitude() - prev_center.latitude()).hypot(cur.longitude() - prev_center.longitude());
            assert!(jump < 0.5, "mode {mode:?} step {step}: center jumped by {jump}°");
            prev_center = cur;
        }
        assert_abs_diff_eq!(start_center.latitude(), prev_center.latitude(), epsilon = 1e-6);
        assert_abs_diff_eq!(start_center.longitude(), prev_center.longitude(), epsilon = 1e-6);
        assert_abs_diff_eq!(start_zoom, transform.view().zoom(), epsilon = 1e-6);
    }
}

#[test]
fn flatten_pitch_rubberbands_and_springs_back_on_both_projections() {
    let elasticity = default_elasticity();
    for (label, is_globe) in [("mercator", false), ("globe", true)] {
        let mut transform = if is_globe {
            globe(ll(0.0, 0.0), 2.0, 0.0, 0.0)
        } else {
            let mut t = Transform::new(ConstrainMode::HeightOnly);
            t.resize(Size::new(800, 600)).unwrap();
            t.jump_to(&CameraOptions { center: Some(ll(0.0, 0.0)), zoom: Some(2.0), ..Default::default() });
            t
        };
        enable_tapered_pitch(&mut transform, DistanceTaper::DEFAULT_PITCH);
        let t0 = Instant::now();
        transform.set_frame_time(Some(t0));

        // At zoom 2 (> 2,000 km), max_pitch_now is 0°; dragging tilt up
        // rubber-bands elastically instead of hitting a dead wall.
        for i in 0..10 {
            let phase = if i == 0 { GesturePhase::Begin } else { GesturePhase::Update };
            transform
                .apply_camera_delta(&CameraDelta { pitch: Some(5.0), elasticity, phase, ..Default::default() })
                .unwrap();
        }
        let peak_pitch = mln_style::math::rad2deg(transform.view().pitch());
        assert!(peak_pitch > 3.0 && peak_pitch < 10.0, "{label}: expected elastic tilt yield, got {peak_pitch}");

        // Releasing springs smoothly back to 0°.
        transform
            .apply_camera_delta(&CameraDelta { elasticity, phase: GesturePhase::End, ..Default::default() })
            .unwrap();
        transform.update_transitions(Some(t0 + Duration::from_millis(150)));
        let mid_pitch = mln_style::math::rad2deg(transform.view().pitch());
        assert!(mid_pitch > 0.5 && mid_pitch < peak_pitch, "{label}: expected mid-spring pitch, got {mid_pitch}");

        // Catching mid-spring-back continues smoothly without jumping down.
        transform
            .apply_camera_delta(&CameraDelta {
                pitch: Some(2.0),
                elasticity,
                phase: GesturePhase::Begin,
                ..Default::default()
            })
            .unwrap();
        let caught_pitch = mln_style::math::rad2deg(transform.view().pitch());
        assert!(caught_pitch > mid_pitch, "{label}: caught pitch {caught_pitch} should rise above {mid_pitch}");

        // Releasing again completes the spring all the way back to 0°.
        let t1 = t0 + Duration::from_millis(200);
        transform.set_frame_time(Some(t1));
        transform
            .apply_camera_delta(&CameraDelta { elasticity, phase: GesturePhase::End, ..Default::default() })
            .unwrap();
        transform.update_transitions(Some(t1 + Duration::from_millis(500)));
        assert_abs_diff_eq!(0.0, mln_style::math::rad2deg(transform.view().pitch()), epsilon = 1e-4);

        // Mid-taper (zoom 7 at equator, where max_pitch_now is between 0° and 60°):
        // dragging past max_pitch_now rubber-bands, dragging back down exits
        // rubber-banding cleanly, and releasing above max_pitch_now springs back to it.
        transform.jump_to(&CameraOptions { zoom: Some(7.0), pitch: Some(5.0), ..Default::default() });
        let eff_max = mln_style::math::rad2deg(transform.state().max_pitch_now());
        assert!(eff_max > 10.0 && eff_max < 55.0, "{label}: expected mid-taper max_pitch_now, got {eff_max}");

        transform
            .apply_camera_delta(&CameraDelta {
                pitch: Some(eff_max - 5.0 + 30.0),
                elasticity,
                phase: GesturePhase::Begin,
                ..Default::default()
            })
            .unwrap();
        let over_pitch = mln_style::math::rad2deg(transform.view().pitch());
        assert!(over_pitch > eff_max + 2.0 && over_pitch <= 60.0, "{label}: over {over_pitch} vs {eff_max}");

        // Drag back below max_pitch_now without releasing: exits rubber-band cleanly.
        transform
            .apply_camera_delta(&CameraDelta {
                pitch: Some(-35.0),
                elasticity,
                phase: GesturePhase::Update,
                ..Default::default()
            })
            .unwrap();
        let below_pitch = mln_style::math::rad2deg(transform.view().pitch());
        assert_abs_diff_eq!(eff_max - 5.0, below_pitch, epsilon = 1e-4);

        // Push past max_pitch_now again and release -> springs back to eff_max.
        transform
            .apply_camera_delta(&CameraDelta {
                pitch: Some(30.0),
                elasticity,
                phase: GesturePhase::Update,
                ..Default::default()
            })
            .unwrap();
        assert!(mln_style::math::rad2deg(transform.view().pitch()) > eff_max + 2.0);
        let t2 = t1 + Duration::from_millis(600);
        transform.set_frame_time(Some(t2));
        transform
            .apply_camera_delta(&CameraDelta { elasticity, phase: GesturePhase::End, ..Default::default() })
            .unwrap();
        transform.update_transitions(Some(t2 + Duration::from_millis(500)));
        assert_abs_diff_eq!(eff_max, mln_style::math::rad2deg(transform.view().pitch()), epsilon = 1e-4);
    }
}

#[test]
fn high_zoom_pitch_elasticity_rubberbands_and_springs_back_universally() {
    let elasticity = default_elasticity();
    for (label, is_globe) in [("mercator", false), ("globe", true)] {
        let mut transform = if is_globe {
            globe(ll(40.0, -74.0), 14.0, 0.0, 50.0)
        } else {
            let mut t = sized(800, 600);
            t.jump_to(&CameraOptions {
                center: Some(ll(40.0, -74.0)),
                zoom: Some(14.0),
                pitch: Some(50.0),
                ..Default::default()
            });
            t
        };
        // Default Fixed(60°) pitch limit with no taper: dragging past 60°
        // yields elastically (between 60° and 70°) and springs back to 60°.
        let t0 = Instant::now();
        transform.set_frame_time(Some(t0));
        transform
            .apply_camera_delta(&CameraDelta {
                pitch: Some(10.0),
                elasticity,
                phase: GesturePhase::Begin,
                ..Default::default()
            })
            .unwrap();
        assert_abs_diff_eq!(60.0, mln_style::math::rad2deg(transform.view().pitch()), epsilon = 1e-4);

        for _ in 0..8 {
            transform
                .apply_camera_delta(&CameraDelta {
                    pitch: Some(5.0),
                    elasticity,
                    phase: GesturePhase::Update,
                    ..Default::default()
                })
                .unwrap();
        }
        let peak = mln_style::math::rad2deg(transform.view().pitch());
        assert!(peak > 63.0 && peak < 70.0, "{label}: expected elastic overshoot above 60°, got {peak}");

        transform
            .apply_camera_delta(&CameraDelta { elasticity, phase: GesturePhase::End, ..Default::default() })
            .unwrap();
        transform.update_transitions(Some(t0 + Duration::from_millis(150)));
        let mid = mln_style::math::rad2deg(transform.view().pitch());
        assert!(mid > 60.5 && mid < peak, "{label}: expected mid-spring pitch above 60°, got {mid}");

        transform.update_transitions(Some(t0 + Duration::from_millis(500)));
        assert_abs_diff_eq!(60.0, mln_style::math::rad2deg(transform.view().pitch()), epsilon = 1e-4);

        // With pitch elasticity disabled (None), dragging past 60° hard-clamps.
        transform
            .apply_camera_delta(&CameraDelta {
                pitch: Some(25.0),
                elasticity: CameraElasticity::default(),
                phase: GesturePhase::Begin,
                ..Default::default()
            })
            .unwrap();
        assert_abs_diff_eq!(60.0, mln_style::math::rad2deg(transform.view().pitch()), epsilon = 1e-4);
    }
}

#[test]
fn globe_zoom_out_tapers_anchor_to_center_and_stops_at_min_zoom() {
    for mode in [GlobePanMode::Turntable, GlobePanMode::Trackball] {
        for anchor in [sc(512.0, 480.0), sc(512.0, 220.0), sc(700.0, 560.0)] {
            let mut transform = sized(1024, 768);
            transform.set_projection(ProjectionDefinition::from_name("vertical-perspective").into());
            transform.jump_to(&CameraOptions {
                center: Some(ll(37.77, -122.42)),
                zoom: Some(4.0),
                ..Default::default()
            });

            // Zoom out past orbital view all the way to min zoom.
            for step in 0..30 {
                let phase = if step == 0 { GesturePhase::Begin } else { GesturePhase::Update };
                transform
                    .apply_camera_delta(&CameraDelta {
                        scale: Some(0.85),
                        anchor: Some(anchor),
                        globe_pan_mode: mode,
                        phase,
                        ..Default::default()
                    })
                    .unwrap();
            }
            let at_min = transform.view().center(WrapMode::Wrapped);
            let z_at_min = transform.view().zoom();
            assert!(
                (at_min.latitude() - 37.77).abs() < 12.0,
                "mode={mode:?} anchor={anchor:?}: zooming out drifted center to lat={:.2}",
                at_min.latitude()
            );

            // Further zoom-out past min zoom leaves center and zoom untouched.
            for _ in 0..20 {
                transform
                    .apply_camera_delta(&CameraDelta {
                        scale: Some(0.85),
                        anchor: Some(anchor),
                        globe_pan_mode: mode,
                        phase: GesturePhase::Update,
                        ..Default::default()
                    })
                    .unwrap();
            }
            let after = transform.view().center(WrapMode::Wrapped);
            assert_abs_diff_eq!(at_min.latitude(), after.latitude(), epsilon = 1e-9);
            assert_abs_diff_eq!(at_min.longitude(), after.longitude(), epsilon = 1e-9);
            assert_abs_diff_eq!(z_at_min, transform.view().zoom(), epsilon = 1e-9);
        }

        // At orbital scale (whole planet visible), zooming out stays strictly
        // center-anchored while zooming in still pulls toward the cursor.
        let mut transform = sized(1024, 768);
        transform.set_projection(ProjectionDefinition::from_name("vertical-perspective").into());
        transform.jump_to(&CameraOptions { center: Some(ll(30.0, 10.0)), zoom: Some(1.5), ..Default::default() });
        let off_center = sc(512.0, 480.0);
        transform
            .apply_camera_delta(&CameraDelta {
                scale: Some(0.8),
                anchor: Some(off_center),
                globe_pan_mode: mode,
                phase: GesturePhase::Begin,
                ..Default::default()
            })
            .unwrap();
        let after_out = transform.view().center(WrapMode::Wrapped);
        assert_abs_diff_eq!(30.0, after_out.latitude(), epsilon = 1e-9);
        assert_abs_diff_eq!(10.0, after_out.longitude(), epsilon = 1e-9);

        transform
            .apply_camera_delta(&CameraDelta {
                scale: Some(1.5),
                anchor: Some(off_center),
                globe_pan_mode: mode,
                phase: GesturePhase::Update,
                ..Default::default()
            })
            .unwrap();
        assert!(
            transform.view().center(WrapMode::Wrapped).latitude() < 28.0,
            "mode={mode:?}: zooming in toward southern cursor should pull south"
        );
    }
}
