//! The picked edge's own Z under each open 2D Chamfer run (#5621): the
//! kernel reads a run's wall just under it when Top of Part Z stands above
//! the edge.
//!
//! Provenance: this codebase's selection walk
//! (`selection::selection_geometry_in`); no vendor material consulted.

use super::*;

/// XY distance (mm) within which a picked chain's end is a point of a run.
const ON_RUN: f64 = 1e-4;
/// A chain whose Z spans more than this (mm) has no single level.
const LEVEL: f64 = 1e-6;
/// [`LEVEL`] on a tilted plane: the 1e-6 mm grid of the feature vertices
/// does not lie along its tool axis.
const LEVEL_TILTED: f64 = 1e-5;

/// For each run of `runs`, the Z of the picked open model chains that
/// spell it, in the frame of the selection walk: `Some(z)` when each such
/// chain is level at the one `z`, else `None`. `frame` is the tilted plane
/// of the walk; the Z is then along its tool axis. `None` keeps the kernel's
/// read under Top of Part Z alone. A pick that does not resolve gives
/// nothing here: the selection walk refuses it by name.
pub(super) fn of_runs(world: &World, setup: Option<&str>, items: &[GeoSel], runs: &[Vec<Point2>], frame: Option<&crate::cl::TiltedFrame>) -> Vec<Option<f64>> {
    let opframe = OpFrame::new(setup.map(str::to_owned), None);
    let tol = if frame.is_some() { LEVEL_TILTED } else { LEVEL };
    let mut edges: Vec<(Point2, Point2, Option<f64>)> = Vec::new();
    for g in items {
        let FeatureSel::Chain(cid) = g.feature else {
            continue;
        };
        let Some(entity) = model::find_by_name(world, &g.entity) else {
            continue;
        };
        let Some(features) = model::features_of(world, &entity) else {
            continue;
        };
        let Some(c) = crate::pick::resolve_chain_of(world, &entity, &features, cid) else {
            continue;
        };
        if c.closed {
            continue;
        }
        let loc = opframe.pose_in_setup(world, &entity).unwrap_or_default();
        let pts: Vec<Point3> = feature::chain_points(&features, &c)
            .iter()
            .map(|p| transform_point(Point3::new(p[0], p[1], p[2]), loc.pos, loc.rot))
            .map(|w| frame.map_or(w, |f| f.to_local(w)))
            .collect();
        let (Some(first), Some(last)) = (pts.first(), pts.last()) else {
            continue;
        };
        let (lo, hi) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.z), hi.max(q.z)));
        let z = (lo.is_finite() && hi.is_finite() && hi - lo <= tol).then_some(hi);
        edges.push((Point2::new(first.x, first.y), Point2::new(last.x, last.y), z));
    }
    runs.iter().map(|run| level_of(run, &edges, tol)).collect()
}

/// The one level of the chains whose two ends lie on `run`.
fn level_of(run: &[Point2], edges: &[(Point2, Point2, Option<f64>)], tol: f64) -> Option<f64> {
    let on = |q: Point2| run.iter().any(|v| (v.x - q.x).hypot(v.y - q.y) <= ON_RUN);
    let mut level: Option<f64> = None;
    for (a, b, z) in edges {
        if !(on(*a) && on(*b)) {
            continue;
        }
        let z = (*z)?;
        match level {
            None => level = Some(z),
            Some(l) if (l - z).abs() > tol => return None,
            Some(_) => {}
        }
    }
    level
}
