//! A rapid under the uncut top of a stock from an earlier setup posts only where that setup really cut. Setup1 cuts a round room; a
//! disc is milled in Setup2 in the room, beside its middle, over its wall, and under its floor. The answer of the post is compared
//! with the cylinder itself, not with a grid of the app.
//! Provenance: our own synthetic fixtures.

use super::*;

const ROOM: (f64, f64, f64) = (-20.0, -8.0, 10.0);
const TOP: f64 = 30.0;
/// The radius of "Mill".
const TOOL: f64 = 3.0;

/// A disc of `radius` at X `x`, from `top` to `bottom`, with its rapids down to `retract`.
fn disc(x: f64, radius: f64, (top, bottom, retract): (f64, f64, f64)) -> OpParams {
    let mut p = super::super::declared_over_9073::disc_at(x, ROOM.1);
    if let OpParams::Circular { radius: r, top_z, bottom_z, clearance_z, retract_z, .. } = &mut p {
        (*r, *top_z, *bottom_z, *clearance_z, *retract_z) =
            (radius, Height::fixed(top), Height::fixed(bottom), Height::fixed(55.0), Some(Height::fixed(retract)));
    }
    p
}

#[test]
fn a_rapid_that_posts_is_inside_what_setup1_cut() {
    let (mut down, mut kept) = (0, 0);
    for floor in [16.0, 20.0, 26.0] {
        for off in [0.0, 1.0, 3.0, 5.0, 8.0, 12.0, 20.0] {
            for low in [18.0, 40.0] {
                let mut d = super::cut_carry::trimmed(false);
                d.activate("Setup1");
                d.add("Room", "Mill", SrcRef::Stock, disc(ROOM.0, ROOM.2, (TOP, floor, 40.0)));
                d.activate("Setup2");
                d.add("Inside", "Mill", SrcRef::Stock, disc(ROOM.0 + off, 6.0, (16.0, 12.0, low)));
                let Some(tp) = model::toolpath_of(&d.world, &model::find_by_name(&d.world, "Inside").expect("op")) else {
                    kept += 1;
                    continue;
                };
                // The middle of the tool stays one tool radius inside the wall, over the floor.
                let air = |p: camcraft_app::geometry::Point3| {
                    p.z >= TOP - 1e-6 || (p.z >= floor - 1e-6 && (p.x - ROOM.0).hypot(p.y - ROOM.1) + TOOL <= ROOM.2 + 1e-3)
                };
                // Z falls along a straight line, so the ends and the places between them tell.
                // After its first cut the disc comes back into room of its own, so only the way in is read.
                let way_in = || tp.path.moves.iter().take_while(|m| m.kind == camcraft_app::cl::MoveKind::Rapid);
                let solid = way_in().any(|m| {
                    (0..=20).map(|i| f64::from(i) / 20.0).any(|t| {
                        let at = |a: f64, b: f64| a + (b - a) * t;
                        !air(camcraft_app::geometry::Point3::new(at(m.from.x, m.to.x), at(m.from.y, m.to.y), at(m.from.z, m.to.z)))
                    })
                });
                let posts = posting::post_setup_unwritten(&d.world).is_ok();
                assert!(!(posts && solid), "floor {floor}, {off} beside the middle, retract {low}: a rapid in metal posts");
                if posts && way_in().any(|m| m.to.z < TOP - 1e-6) {
                    down += 1;
                } else {
                    kept += 1;
                }
            }
        }
    }
    println!("{down} go down in the room with a rapid, {kept} stay over the top or are held");
    assert!(down > 0 && kept > 21, "{down} go down in the room, {kept} do not");
}
