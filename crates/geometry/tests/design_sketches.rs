//! The sketches of a SolidCraft design as cuttable profiles. Provenance: our
//! own plate and its script-added sketches (testdata/models/linked_sketches.py).

use camcraft_geometry::design_sketches::{DesignSketch, DesignSketches, LAYER, parse};
use camcraft_geometry::drawing::Entity2D;
use camcraft_geometry::dxf::CURVE_TOLERANCE_MM;

const LINKED: &[u8] = include_bytes!("../../../testdata/models/linked_sketches.sc");
const EDITED: &[u8] = include_bytes!("../../../testdata/models/linked_sketches_edited.sc");

#[track_caller]
fn sketch<'a>(all: &'a DesignSketches, name: &str) -> &'a DesignSketch {
    all.sketches.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no '{name}'"))
}

fn laid<'a>(s: &'a DesignSketch, id: &str) -> Vec<&'a Entity2D> {
    s.data
        .primitives()
        .iter()
        .zip(&s.curve_ids)
        .filter(|(_, i)| *i == id)
        .map(|(p, _)| &p.primitive)
        .collect()
}

#[test]
fn a_spiral_is_one_open_chain_of_tangent_arcs_and_the_circle_stays_exact() {
    let all = parse(LINKED).expect("read");
    assert!(all.unusable.is_empty(), "{:?}", all.unusable);
    let s = sketch(&all, "SpiralSketch");
    assert_eq!((s.plane.origin, s.construction), ([0.0, 0.0, 11.0], 1));
    assert_eq!(s.curve_ids.len(), s.data.primitives().len());
    assert_eq!(s.data.layers(), [LAYER]);
    let chains = s.data.chains();
    assert_eq!((chains.open.len(), chains.closed.len(), chains.rejected.len()), (1, 1, 0));
    let [Entity2D::Circle { center, radius }] = laid(s, "c1")[..] else { panic!("one circle") };
    assert_eq!((center.x, center.y, *radius), (10.0, 0.0, 8.0));
    // Each arc end lies on the drawn spiral r = 4 + 5 turns about (-40, 0).
    // The fit curve itself is an interpolation, near the spiral between its
    // points; its free ends stray the most, by up to 0.03 mm here.
    let spiral = laid(s, "s1");
    assert!(spiral.len() > 40, "{}", spiral.len());
    for (i, arc) in spiral.iter().enumerate() {
        let Entity2D::Arc { center, radius, start_angle, sweep_angle } = arc else {
            panic!("arc {i}: {arc:?}")
        };
        for a in [0.0, 0.5, 1.0].map(|f| start_angle + f * sweep_angle) {
            let (x, y) = (center.x + radius * a.cos() + 40.0, center.y + radius * a.sin());
            let off = (x.hypot(y) - 4.0) / 5.0 - y.atan2(x) / std::f64::consts::TAU;
            assert!((off - off.round()).abs() * 5.0 < 0.05, "arc {i} at {x}, {y}");
        }
    }
}

#[test]
fn an_ellipse_closes_within_the_tolerance_and_a_conic_keeps_its_ends() {
    let all = parse(LINKED).expect("read");
    let s = sketch(&all, "ShapesSketch");
    let chains = s.data.chains();
    assert_eq!((chains.closed.len(), chains.open.len()), (1, 1));
    for arc in laid(s, "e1") {
        let Entity2D::Arc { center, radius, start_angle, sweep_angle } = arc else { continue };
        let a = start_angle + 0.5 * sweep_angle;
        let (x, y) = (center.x + radius * a.cos(), center.y + radius * a.sin());
        // The distance to the ellipse, to first order.
        let f = (x / 10.0).powi(2) + (y / 4.0).powi(2) - 1.0;
        let g = (2.0 * x / 100.0).hypot(2.0 * y / 16.0);
        assert!((f / g).abs() <= CURVE_TOLERANCE_MM * 1.01, "{x}, {y}: {}", f / g);
    }
    let (lo, hi) = s.data.bounds().expect("bounds");
    assert!((lo.x + 10.0).abs() < 1e-2 && (hi.x - 30.0).abs() < 1e-2, "{lo:?} {hi:?}");
}

#[test]
fn an_arc_drawn_on_the_underside_closes_its_outline() {
    let all = parse(LINKED).expect("read");
    let s = sketch(&all, "UndersideSketch");
    let chains = s.data.chains();
    assert_eq!((chains.closed.len(), chains.open.len()), (1, 0));
    let [Entity2D::Arc { radius, sweep_angle, .. }] = laid(s, "a1")[..] else { panic!("one arc") };
    assert!((radius - 10.0).abs() < 1e-12);
    assert!((sweep_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
}

#[test]
fn a_curve_keeps_its_id_through_an_edit() {
    let (before, after) = (parse(LINKED).expect("read"), parse(EDITED).expect("read"));
    let (a, b) = (sketch(&before, "GrooveSketch"), sketch(&after, "GrooveSketch"));
    assert_eq!((a.curve_ids.as_slice(), b.curve_ids.as_slice()), (&["l1".into(), "l2".into()][..], &["l1".into()][..]));
    let renamed = sketch(&after, "PocketOutline");
    assert_eq!(renamed.feature, sketch(&before, "PocketSketch").feature);
}
