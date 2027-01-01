//! Does each fixture of the setup that clamps the part stand in the setup
//! that a rotary turns? A clamp that is missing there is steel that no check
//! sees.
//!
//! Provenance: our own design. Area and volume of a closed mesh are plain
//! vector algebra, and a rigid move changes neither.
//!
//! A fixture belongs to one setup, so the turned setup has a copy of each.
//! A copy is known by its shape and not by its place: the user states where
//! it stands after the turn, as for each fixture. Two equal clamps need two
//! copies.

use flecs_ecs::prelude::World;

use crate::geometry::{Point3, Triangle};
use crate::{fixture, model};

/// How far two readings of one shape may differ, as a part of the reading:
/// the rounding of a mesh that was turned and written to a file.
const SAME: f64 = 1e-4;

/// What a move does not change. `None`: the fixture has no readable mesh.
#[derive(Clone, Copy, Debug)]
struct Shape {
    facets: usize,
    area: f64,
    volume: f64,
}

fn shape(tris: &[Triangle]) -> Option<Shape> {
    let about = tris.first()?.a;
    let (mut area, mut volume) = (0.0, 0.0);
    for t in tris {
        let (a, b, c): (Point3, Point3, Point3) = (t.a - about, t.b - about, t.c - about);
        let n = (b - a).cross(c - a);
        area += 0.5 * n.dot(n).sqrt();
        volume += a.dot(b.cross(c)) / 6.0;
    }
    (area.is_finite() && volume.is_finite()).then_some(Shape { facets: tris.len(), area, volume })
}

fn same(a: Option<Shape>, b: Option<Shape>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return a.is_none() && b.is_none() };
    // The volume is judged on the scale of the area: a thin plate has almost none.
    let room = SAME * a.area.max(b.area).powf(1.5);
    a.facets == b.facets && (a.area - b.area).abs() <= SAME * a.area.max(b.area) && (a.volume - b.volume).abs() <= room
}

/// The fixtures of `base` that have no copy in the setup `name`, by name.
pub(super) fn missing(world: &World, base: &str, name: &str) -> Vec<String> {
    let of = |s: &str| -> Vec<(String, Option<Shape>)> {
        fixture::tagged(world, Some(s))
            .into_iter()
            .map(|(n, e)| (n, model::world_facets(world, &e).and_then(|t| shape(&t))))
            .collect()
    };
    let mut here = of(name);
    of(base)
        .into_iter()
        .filter(|(_, want)| match here.iter().position(|(_, got)| same(*want, *got)) {
            Some(i) => {
                here.swap_remove(i);
                false
            }
            None => true,
        })
        .map(|(n, _)| n)
        .collect()
}
