//! The paths drawn from a part's shape: how even the spiral is, that it never
//! comes nearer than stated, and that the fit keeps both.
//!
//! Gate map: covers geometry::part_paths.
//! Provenance: our own shapes and plane geometry.

use camcraft_geometry::drawing::Entity2D as Primitive;
use camcraft_geometry::geo2d::{Loop, Point2, Region, point_segment_distance};
use camcraft_geometry::part_paths::{FIT_MM, PathError, START_AIR_MM, Spiral, outline, sketch};

const SPIRAL: Spiral = Spiral { diameter: 10.0, stepover: 1.0, leave: 0.25, climb: true };

fn rect(x: f64, y: f64) -> Vec<Point2> {
    [(-x, -y), (x, -y), (x, y), (-x, y)].map(|(x, y)| Point2::new(x, y)).to_vec()
}

/// A block with a deep notch in its top edge.
fn notched() -> Vec<Point2> {
    [(-30.0, -20.0), (30.0, -20.0), (30.0, 20.0), (10.0, 20.0), (10.0, 0.0), (-10.0, 0.0), (-10.0, 20.0), (-30.0, 20.0)]
        .map(|(x, y)| Point2::new(x, y))
        .to_vec()
}

fn away(ring: &[Point2], p: Point2) -> f64 {
    (0..ring.len()).map(|i| point_segment_distance(p, ring[i], ring[(i + 1) % ring.len()])).fold(f64::INFINITY, f64::min)
}

/// Points along the fitted drawing, in order.
fn walk(runs: &[Vec<Point2>], closed: bool) -> Vec<Point2> {
    let data = sketch(runs, closed).expect("sketch");
    let mut out = Vec::new();
    for item in data.primitives() {
        for k in 0..=40 {
            let t = f64::from(k) / 40.0;
            out.push(match item.primitive {
                Primitive::Line { start, end } => Point2::new(start.x + (end.x - start.x) * t, start.y + (end.y - start.y) * t),
                Primitive::Arc { center, radius, start_angle, sweep_angle } => {
                    let a = start_angle + sweep_angle * t;
                    Point2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
                }
                Primitive::Circle { .. } => panic!("a path has no circle"),
            });
        }
    }
    out
}

#[test]
fn the_spiral_starts_off_the_stock_and_ends_with_a_whole_round_at_the_wall_stock() {
    let (part, stock) = (rect(30.0, 20.0), rect(45.0, 35.0));
    let path = walk(&[SPIRAL.path(&part, &stock).expect("path")], false);
    let ends = [path[0], path[path.len() - 1]];
    assert!(away(&stock, ends[0]) >= SPIRAL.diameter / 2.0 + START_AIR_MM - 0.01, "starts in the stock: {ends:?}");
    let near = path.iter().map(|p| away(&part, *p)).fold(f64::INFINITY, f64::min);
    assert!((near - 5.25).abs() <= 2.0 * FIT_MM, "nearest {near}");
    // The last round touches all four sides.
    let last: Vec<Point2> = path.iter().copied().filter(|p| away(&part, *p) < 5.25 + 2.0 * FIT_MM).collect();
    for (x, y) in [(35.25, 0.0), (-35.25, 0.0), (0.0, 25.25), (0.0, -25.25)] {
        assert!(away(&last, Point2::new(x, y)) < 0.01, "no wall pass at {x}, {y}");
    }
}

#[test]
fn each_round_comes_in_by_the_stepover_everywhere() {
    for part in [rect(30.0, 20.0), notched()] {
        let path = walk(&[SPIRAL.path(&part, &rect(45.0, 35.0)).expect("path")], false);
        // Where the path crosses rays from the centre of the long sides and a corner.
        for (from, dir) in [((0.0, -20.0), (0.0, -1.0)), ((30.0, 0.0), (1.0, 0.0)), ((30.0, 20.0), (0.6, 0.8))] {
            let mut hits: Vec<f64> = path
                .windows(2)
                .filter_map(|w| {
                    let side = |p: Point2| (p.x - from.0) * dir.1 - (p.y - from.1) * dir.0;
                    let along = |p: Point2| (p.x - from.0) * dir.0 + (p.y - from.1) * dir.1;
                    let (a, b) = (side(w[0]), side(w[1]));
                    (a * b <= 0.0 && a != b && along(w[0]) > 0.0).then(|| along(w[0]) + (along(w[1]) - along(w[0])) * a / (a - b))
                })
                .collect();
            hits.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            assert!(hits.len() > 20, "{} rounds", hits.len());
            let steps: Vec<f64> = hits.windows(2).map(|w| w[0] - w[1]).collect();
            assert!(steps.iter().all(|s| *s <= 1.0 + 3.0 * FIT_MM && *s >= -2.0 * FIT_MM), "{steps:?}");
            assert!(steps[..steps.len() - 2].iter().all(|s| (s - 1.0).abs() < 3.0 * FIT_MM), "{steps:?}");
        }
    }
}

#[test]
fn a_hollow_is_bridged() {
    let path = SPIRAL.path(&notched(), &rect(45.0, 35.0)).expect("path");
    assert!(path.iter().all(|p| p.x.abs() > 30.0 || p.y.abs() > 25.0), "the path goes into the notch");
}

#[test]
fn climb_goes_clockwise_and_conventional_the_other_way() {
    for climb in [true, false] {
        let path = Spiral { climb, ..SPIRAL }.path(&rect(30.0, 20.0), &rect(45.0, 35.0)).expect("path");
        let area: f64 = path.windows(2).map(|w| w[0].x * w[1].y - w[1].x * w[0].y).sum();
        assert_eq!(area < 0.0, climb);
    }
}

#[test]
fn a_round_part_is_laid_in_few_arcs() {
    let ring = |r: f64, n: u32| (0..n).map(|k| f64::from(k) * std::f64::consts::TAU / f64::from(n)).map(|a| Point2::new(r * a.cos(), r * a.sin())).collect::<Vec<_>>();
    let path = SPIRAL.path(&ring(20.0, 180), &ring(30.0, 128)).expect("path");
    let data = sketch(&[path], false).expect("sketch");
    assert!(data.primitives().len() < 1200, "{} pieces", data.primitives().len());
}

#[test]
fn the_outline_keeps_its_distance_and_follows_a_hollow() {
    let part = Region::new(vec![Loop::new(notched()).expect("loop")]).expect("region");
    let runs = outline(&part, 3.0).expect("outline");
    assert_eq!(runs.len(), 1);
    let path = walk(&runs, true);
    assert!(path.iter().all(|p| (away(&notched(), *p) - 3.0).abs() < 0.02 || p.x.abs() <= 7.1 && p.y > 0.0));
    assert!(path.iter().any(|p| p.x.abs() < 1.0 && (p.y - 3.0).abs() < 0.02), "the notch is not followed");
    assert_eq!(outline(&part, -25.0), Err(PathError::Collapsed));
}

#[test]
fn a_bad_number_is_refused_by_name() {
    let run = |s: Spiral| s.path(&rect(30.0, 20.0), &rect(45.0, 35.0)).expect_err("refused").to_string();
    assert!(run(Spiral { stepover: 0.0, ..SPIRAL }).contains("stepover"));
    assert!(run(Spiral { stepover: 11.0, ..SPIRAL }).contains("ridges"));
    assert!(run(Spiral { stepover: 0.001, ..SPIRAL }).contains("too small"));
    let far = Spiral { stepover: 0.05, ..SPIRAL }.path(&rect(30.0, 20.0), &rect(200.0, 200.0));
    assert!(far.expect_err("too many").to_string().contains("rounds"));
    assert!(run(Spiral { leave: -0.1, ..SPIRAL }).contains("stock to leave"));
    assert!(run(Spiral { diameter: f64::NAN, ..SPIRAL }).contains("tool diameter"));
    assert_eq!(SPIRAL.path(&[], &rect(1.0, 1.0)), Err(PathError::NoOutline));
}

/// The end of the last round once lay on a joint of its own start, and the
/// drawing was refused for some sizes and not for others.
#[test]
fn a_spiral_of_any_size_is_one_line() {
    for w in 0..12 {
        for k in 1..=9 {
            let half = 6.0 + f64::from(w) * 0.37;
            let spiral = Spiral { diameter: 4.0, stepover: 0.25 * f64::from(k), leave: 0.1 * f64::from(k % 3), climb: k % 2 == 0 };
            let round: Vec<Point2> = (0..48).map(|i| f64::from(i) * std::f64::consts::TAU / 48.0).map(|a| Point2::new(half * a.cos(), half * a.sin())).collect();
            for part in [rect(half, 6.0), round] {
                let path = spiral.path(&part, &rect(15.0, 12.0)).expect("path");
                sketch(&[path], false).unwrap_or_else(|e| panic!("{spiral:?} round {half}: {e}"));
            }
        }
    }
}
