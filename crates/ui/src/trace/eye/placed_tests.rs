//! The eye carried into the field's frame sees the field as the scene holds
//! it. Provenance: our own rigid-motion math.
//!
//! Gate map: covers ui::trace::eye::placed.

use super::*;
use camcraft_app::geometry::quat_from_euler;

/// Turned 90 degrees about X with a lean, off the origin.
fn held() -> Location {
    Location { pos: Point3::new(12.0, -7.0, 30.0), rot: quat_from_euler(1.57, 0.2, -0.4), ..Location::default() }
}

fn near(a: Point3, b: Point3) {
    assert!((a - b).dot(a - b).sqrt() < 1e-9, "{a:?} for {b:?}");
}

fn project(m: &[[f32; 4]; 4], p: Point3) -> [f64; 4] {
    let c = [p.x, p.y, p.z, 1.0];
    std::array::from_fn(|row| (0..4).map(|k| f64::from(m[k][row]) * c[k]).sum())
}

#[test]
fn a_point_of_the_field_lands_where_the_scene_shows_it() {
    let mvp = [[0.9, 0.1, 0.3, 0.2], [-0.2, 1.1, 0.4, 0.5], [0.05, -0.3, 0.7, 0.6], [3.0, -2.0, 1.0, 9.0]];
    let carried = projection_of(&mvp, held());
    for p in [Point3::ZERO, Point3::new(20.0, 5.0, -8.0), Point3::new(-3.0, 40.0, 11.0)] {
        let (a, b) = (project(&carried, p), project(&mvp, transform_point(p, held().pos, held().rot)));
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4), "{a:?} for {b:?}");
    }
}

#[test]
fn the_camera_the_lamp_and_the_work_turn_come_along() {
    let scene = |p| transform_point(p, held().pos, held().rot);
    let cam = preview_camera(&Camera::default()).expect("a camera");
    let c = camera_into(held(), cam);
    near(scene(c.eye), cam.eye);
    for (a, b) in [(c.fwd, cam.fwd), (c.right, cam.right), (c.up, cam.up), (direction_into(held(), LIGHT), LIGHT)] {
        near(quat_rotate_point(held().rot, a), b);
    }
    let t = Turn { origin: [1.0, 2.0, 3.0], dir: [1.0, 0.0, 0.0], angle: 0.5 };
    let back = turn_into(held(), t);
    let p = |a: [f64; 3]| Point3::new(a[0], a[1], a[2]);
    near(scene(p(back.origin)), p(t.origin));
    near(quat_rotate_point(held().rot, p(back.dir)), p(t.dir));
}
