use super::*;

const R: f64 = 3.0;
const CHORD: f64 = 0.005;

fn job(corner: f64, deg: f64) -> ShapedRaster {
    ShapedRaster {
        cutter: ShapedCutter { radius: R, corner, shank_radius: R, flute_len: 30.0 },
        direction_deg: deg,
        stepover: 2.0,
        tolerance: 4.0 * CHORD,
        bottom_z: 0.0,
        clearance_z: 30.0,
        retract_z: None,
        stock_top_z: 12.0,
        feed: 500.0,
        plunge_feed: 200.0,
    }
}

/// A height field on a grid of `n` cells over a square of `side`, no walls.
fn field(n: usize, side: f64, z: &dyn Fn(f64, f64) -> f64) -> Vec<Triangle> {
    let s = side / n as f64;
    let p = |i: usize, j: usize| Point3::new(s * i as f64, s * j as f64, z(s * i as f64, s * j as f64));
    (0..n).flat_map(|i| (0..n).map(move |j| (i, j))).flat_map(|(i, j)| {
        [Triangle::new(p(i, j), p(i + 1, j), p(i + 1, j + 1)), Triangle::new(p(i, j), p(i + 1, j + 1), p(i, j + 1))]
    }).collect()
}

/// How deep the cutter at `tip` stands in the field `z`, by points of its
/// underside: the measure is not the planner's.
fn deep(tip: Point3, corner: f64, side: f64, z: &dyn Fn(f64, f64) -> f64) -> f64 {
    let mut worst = f64::NEG_INFINITY;
    for a in 0..32 {
        let (s, c) = (f64::from(a) * std::f64::consts::TAU / 32.0).sin_cos();
        for k in 0..=12 {
            let q = R * f64::from(k) / 12.0;
            let over = (q - (R - corner)).max(0.0);
            let (x, y) = (tip.x + q * c, tip.y + q * s);
            if (0.0..=side).contains(&x) && (0.0..=side).contains(&y) {
                worst = worst.max(z(x, y) - tip.z - (corner - (corner * corner - over * over).max(0.0).sqrt()));
            }
        }
    }
    worst
}

fn cuts(path: &Toolpath) -> Vec<Point3> {
    let mut out = Vec::new();
    for m in path.moves.iter().filter(|m| m.kind != MoveKind::Rapid) {
        for k in 0..=8 {
            let t = f64::from(k) / 8.0;
            out.push(Point3::new(m.from.x + (m.to.x - m.from.x) * t, m.from.y + (m.to.y - m.from.y) * t, m.from.z + (m.to.z - m.from.z) * t));
        }
    }
    out
}

/// On a wavy field each tool, along and across the lines, stays out of the
/// model, and comes down on it: no line rides over the ground.
#[test]
fn the_lines_ride_the_field_and_do_not_enter_it() {
    let (n, side) = (24, 24.0);
    let wave = |x: f64, y: f64| 6.0 + 2.0 * (x * 0.3).sin() + 1.5 * (y * 0.25).cos();
    let facets = field(n, side, &wave);
    let sag = 0.035; // the most that the waves stand over the chords of the mesh
    for (corner, deg) in [(0.0, 0.0), (1.0, 0.0), (0.0, 90.0), (1.0, 30.0)] {
        let path = shaped_raster(&facets, &job(corner, deg)).expect("a raster");
        let all = cuts(&path);
        let on = all.iter().filter(|t| t.z < 10.0).map(|t| deep(*t, corner, side, &wave)).collect::<Vec<_>>();
        let worst = on.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!(worst <= CHORD + sag, "corner {corner} at {deg}: {worst:.4} mm in the model");
        let ride = on.iter().filter(|d| **d > -0.1).count();
        assert!(ride * 10 > on.len() * 9, "corner {corner} at {deg}: {ride} of {} points ride the ground", on.len());
    }
}

/// A step in the ground: the line climbs the wall on its low side, and the
/// foot of the wall is reached by the rim.
#[test]
fn a_wall_is_climbed_and_its_foot_is_reached() {
    let p = Point3::new;
    let quad = |a: Point3, b: Point3, c: Point3, d: Point3| [Triangle::new(a, b, c), Triangle::new(a, c, d)];
    let facets: Vec<Triangle> = [
        quad(p(0.0, 0.0, 2.0), p(15.0, 0.0, 2.0), p(15.0, 10.0, 2.0), p(0.0, 10.0, 2.0)),
        quad(p(15.0, 0.0, 2.0), p(15.0, 0.0, 8.0), p(15.0, 10.0, 8.0), p(15.0, 10.0, 2.0)),
        quad(p(15.0, 0.0, 8.0), p(30.0, 0.0, 8.0), p(30.0, 10.0, 8.0), p(15.0, 10.0, 8.0)),
    ].concat();
    let path = shaped_raster(&facets, &job(0.0, 0.0)).expect("a raster");
    let low = cuts(&path).iter().filter(|t| t.z < 2.01).map(|t| t.x).fold(0.0, f64::max);
    assert!(low <= 12.001 && low > 12.0 - 0.02, "the axis stands a radius off the wall: {low}");
    assert!(cuts(&path).iter().all(|t| t.z >= 2.0 - 1e-6 && (t.x <= 12.0 + 1e-3 || t.z >= 8.0 - 1e-6)));
}

/// A line stops where the ground falls below Bottom, and a gap in the part
/// that the tool falls into is crossed on the clearance plane.
#[test]
fn a_line_stays_off_ground_below_bottom() {
    let p = Point3::new;
    let strip = |x0: f64, x1: f64, z: f64| [
        Triangle::new(p(x0, 0.0, z), p(x1, 0.0, z), p(x1, 10.0, z)),
        Triangle::new(p(x0, 0.0, z), p(x1, 10.0, z), p(x0, 10.0, z)),
    ];
    let facets = [strip(0.0, 10.0, 5.0), strip(10.0, 30.0, -4.0), strip(30.0, 40.0, 5.0)].concat();
    let path = shaped_raster(&facets, &job(0.0, 0.0)).expect("a raster");
    assert!(cuts(&path).iter().all(|t| t.z >= 5.0 - 1e-6), "no cut below the two tops");
    assert!(!cuts(&path).iter().any(|t| (13.1..26.9).contains(&t.x)), "nothing over the gap at a feed");
    // Lines that are no more than the stepover apart, over the whole width.
    let mut ys: Vec<f64> = path.moves.iter().filter(|m| m.kind == MoveKind::Feed && m.from.y == m.to.y).map(|m| m.to.y).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    assert!(ys[0] < 0.01 && ys[ys.len() - 1] > 9.99 && ys.windows(2).all(|w| w[1] - w[0] <= 2.0 + 1e-9), "{ys:?}");
}

#[test]
fn a_shape_that_makes_no_raster_is_refused_by_name() {
    let facets = field(2, 10.0, &|_, _| 5.0);
    for (edit, word) in [
        (ShapedRaster { stepover: 0.0, ..job(0.0, 0.0) }, "stepover"),
        (ShapedRaster { stepover: 6.1, ..job(0.0, 0.0) }, "stepover"),
        (ShapedRaster { stepover: 1e-4, ..job(0.0, 0.0) }, "lines"),
        (ShapedRaster { direction_deg: f64::NAN, ..job(0.0, 0.0) }, "direction"),
        (ShapedRaster { clearance_z: 12.5, ..job(0.0, 0.0) }, "Clearance Z"),
        (ShapedRaster { bottom_z: 9.0, ..job(0.0, 0.0) }, "Bottom Z"),
    ] {
        let why = shaped_raster(&facets, &edit).expect_err(word).to_string();
        assert!(why.contains(word), "{word}: {why}");
    }
}
