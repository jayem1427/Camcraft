use super::*;
use crate::brep_faces::{BodySpan, BrepEdge, BrepFace, EdgeCurve};
use crate::geometry::Point3;

type Quad = [V; 4];
/// One side of a quad: its ends on a fine lattice, its ends, its faces.
type Rim = ([[i64; 3]; 2], [V; 2], BTreeSet<u32>);

/// A solid of flat faces, each one or more quads that turn counterclockwise
/// seen from outside. Two faces share an edge where their rims share a side.
fn solid(faces: &[Vec<Quad>]) -> (BrepFaces, Vec<Triangle>) {
    let key = |p: V| p.map(|v| (v * 1000.0).round() as i64);
    let point = |p: V| Point3::new(p[0], p[1], p[2]);
    let (mut tris, mut owner) = (Vec::new(), Vec::new());
    let mut sides: Vec<Rim> = Vec::new();
    let mut table = Vec::new();
    for (f, quads) in faces.iter().enumerate() {
        let f = f as u32;
        for q in quads {
            for [a, b, c] in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                tris.push(Triangle { a: point(a), b: point(b), c: point(c) });
                owner.push(f);
            }
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                let mut at = [key(a), key(b)];
                at.sort_unstable();
                match sides.iter_mut().find(|s| s.0 == at) {
                    Some(s) => {
                        s.2.insert(f);
                    }
                    None => sides.push((at, [a, b], BTreeSet::from([f]))),
                }
            }
        }
        let normal = cross(sub(quads[0][1], quads[0][0]), sub(quads[0][2], quads[0][0]));
        table.push(BrepFace { surface: FaceSurface::Plane { origin: quads[0][0], normal }, forward: true, edges: Vec::new(), body: 0 });
    }
    let edges: Vec<BrepEdge> = sides
        .into_iter()
        .filter(|s| s.2.len() > 1)
        .map(|(_, [a, b], faces)| BrepEdge {
            curve: EdgeCurve::Line { a, b },
            faces: faces.into_iter().collect(),
            seam: false,
            tolerance: 1e-6,
            gap_mm: None,
            ends: [a, b],
        })
        .collect();
    let bodies = vec![BodySpan { kind: BodyKind::Solid, facets: 0..tris.len(), faces: 0..table.len(), edges: 0..edges.len() }];
    let ranges = crate::face_ranges::from_tri_face(&owner, table.len()).expect("ranges");
    (BrepFaces { ranges, faces: table, edges, bodies, chord_mm: 0.01 }, tris)
}

/// A 60 x 40 block from `z0` to `z1`: bottom, top, left, right, front, back.
/// With `pocket` the top is a ring about a pocket over `pocket.0..1` of x and
/// `pocket.2..3` of y with its floor at `pocket.4`; then come the floor and the
/// pocket's four walls.
fn block(z0: f64, z1: f64, pocket: Option<[f64; 5]>) -> Vec<Vec<Quad>> {
    let (x, y) = (60.0, 40.0);
    let wall = |a: [f64; 2], b: [f64; 2], lo: f64, hi: f64| vec![[[a[0], a[1], lo], [b[0], b[1], lo], [b[0], b[1], hi], [a[0], a[1], hi]]];
    let flat = |c: [[f64; 2]; 4], z: f64| c.map(|p| [p[0], p[1], z]);
    let mut faces = vec![
        vec![flat([[0.0, 0.0], [0.0, y], [x, y], [x, 0.0]], z0)],
        vec![flat([[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]], z1)],
        wall([0.0, y], [0.0, 0.0], z0, z1),
        wall([x, 0.0], [x, y], z0, z1),
        wall([0.0, 0.0], [x, 0.0], z0, z1),
        wall([x, y], [0.0, y], z0, z1),
    ];
    if let Some([a, b, c, d, floor]) = pocket {
        let (outer, inner) = ([[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]], [[a, c], [b, c], [b, d], [a, d]]);
        faces[1] = (0..4).map(|k| flat([outer[k], outer[(k + 1) % 4], inner[(k + 1) % 4], inner[k]], z1)).collect();
        faces.push(vec![flat(inner, floor)]);
        for k in 0..4 {
            faces.push(wall(inner[(k + 1) % 4], inner[k], floor, z1));
        }
    }
    faces
}

fn pairs(old: &[Vec<Quad>], new: &[Vec<Quad>]) -> Pairs {
    let (a, b) = (solid(old), solid(new));
    pair((&a.0, &a.1), (&b.0, &b.1)).expect("both tile")
}

#[test]
fn the_same_solid_pairs_each_face_with_itself_in_any_order() {
    let old = block(0.0, 12.0, Some([10.0, 50.0, 10.0, 30.0, 4.0]));
    let mut new = old.clone();
    new.reverse();
    let n = old.len() as u32;
    assert_eq!(pairs(&old, &new), (0..n).map(|i| Ok(n - 1 - i)).collect::<Pairs>());
}

/// The part grew 1 mm, and a new shallow pocket puts its floor where the old
/// top was. Most of the old top lies on that floor, but it is another face.
#[test]
fn a_pocket_floor_at_the_height_of_the_old_top_is_not_the_top() {
    let old = block(0.0, 12.0, None);
    let new = block(0.0, 13.0, Some([2.0, 58.0, 2.0, 38.0, 12.0]));
    let got = pairs(&old, &new);
    assert_eq!(got[1], Err(Why::Unsure));
    assert_eq!([got[0], got[2], got[3], got[4], got[5]], [Ok(0), Ok(2), Ok(3), Ok(4), Ok(5)], "the right faces beside it stay paired");
}

/// A strip between two walls that stayed, with both of its ends moved: it
/// could be another face that slid in.
#[test]
fn a_face_that_only_two_parallel_walls_hold_is_not_sure() {
    let old = block(0.0, 12.0, None);
    let got = pairs(&old, &slid(&old, [5.0, 0.0, 0.0]));
    assert_eq!([got[2], got[3]], [Err(Why::Moved); 2]);
    // The top, the floor and the two long walls hold each other all round the
    // x axis, but nothing holds them along it.
    assert_eq!([got[0], got[1], got[4], got[5]], [Err(Why::Unsure); 4]);
}

#[test]
fn a_face_that_moved_or_turned_round_has_no_partner() {
    let old = block(0.0, 12.0, None);
    assert_eq!(pairs(&old, &block(0.0, 12.01, None))[1], Err(Why::Moved));
    // The old top's plane now holds the bottom of the part.
    let got = pairs(&old, &block(12.0, 24.0, None));
    assert!(got.iter().all(Result::is_err), "{got:?}");
}

#[test]
fn a_face_cut_in_two_has_no_one_answer() {
    // The top as two faces, cut 2 mm wide at x 40: the larger piece is not it.
    let old = block(0.0, 12.0, None);
    let mut new = block(0.0, 12.0, None);
    let top = |a: f64, b: f64| vec![[[a, 0.0, 12.0], [b, 0.0, 12.0], [b, 40.0, 12.0], [a, 40.0, 12.0]]];
    new[1] = top(0.0, 40.0);
    new.push(top(42.0, 60.0));
    assert_eq!(pairs(&old, &new)[1], Err(Why::Unsure));
    assert_eq!(pairs(&new, &old)[1], Err(Why::Unsure), "nor have two faces that were joined");
}

/// A sliver cannot be judged, but one far away says nothing about the top.
#[test]
fn a_sliver_on_the_same_plane_far_away_does_not_cost_the_pair() {
    let strip = |x: f64| vec![[[x, 0.0, 12.0], [x + 0.01, 0.0, 12.0], [x + 0.01, 40.0, 12.0], [x, 30.0, 12.0]]];
    let old = block(0.0, 12.0, None);
    let (mut far, mut over) = (old.clone(), old.clone());
    far.push(strip(90.0));
    over.push(strip(30.0));
    assert_eq!(pairs(&old, &far)[1], Ok(1));
    assert_eq!(pairs(&old, &over)[1], Err(Why::Unsure));
}

/// A 1 mm chamfer on the edge of the top and the front parts the two faces.
#[test]
fn a_chamfer_laid_between_two_faces_keeps_both() {
    let old = block(0.0, 12.0, None);
    let mut new = block(0.0, 12.0, None);
    new[1] = vec![[[0.0, 1.0, 12.0], [60.0, 1.0, 12.0], [60.0, 40.0, 12.0], [0.0, 40.0, 12.0]]];
    new[4] = vec![[[0.0, 0.0, 0.0], [60.0, 0.0, 0.0], [60.0, 0.0, 11.0], [0.0, 0.0, 11.0]]];
    // The two end walls lose the corner.
    new[2] = vec![
        [[0.0, 40.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 11.0], [0.0, 1.0, 12.0]],
        [[0.0, 40.0, 0.0], [0.0, 1.0, 12.0], [0.0, 40.0, 12.0], [0.0, 40.0, 12.0]],
    ];
    new[3] = vec![
        [[60.0, 0.0, 0.0], [60.0, 40.0, 0.0], [60.0, 40.0, 12.0], [60.0, 1.0, 12.0]],
        [[60.0, 0.0, 0.0], [60.0, 1.0, 12.0], [60.0, 0.0, 11.0], [60.0, 0.0, 11.0]],
    ];
    new.push(vec![[[0.0, 0.0, 11.0], [60.0, 0.0, 11.0], [60.0, 1.0, 12.0], [0.0, 1.0, 12.0]]]);
    let all: Pairs = (0..6).map(Ok).collect();
    assert_eq!(pairs(&old, &new), all);
    assert_eq!(pairs(&new, &old)[..6], all[..], "and so does taking it off");
}

#[test]
fn an_open_body_and_an_unread_surface_are_never_paired() {
    let b = block(0.0, 12.0, None);
    let (mut old, tris) = solid(&b);
    let (new, _) = solid(&b);
    old.faces[1].surface = FaceSurface::Spline;
    assert_eq!(pair((&old, &tris), (&new, &tris)).expect("tiles")[1], Err(Why::Unreadable));
    old.bodies[0].kind = BodyKind::Sheet;
    assert!(pair((&old, &tris), (&new, &tris)).expect("tiles").iter().all(|p| *p == Err(Why::Unreadable)));
    assert_eq!(pair((&old, &tris[1..]), (&new, &tris)), None, "a table of other facets is not read");
}

fn slid(faces: &[Vec<Quad>], by: V) -> Vec<Vec<Quad>> {
    let mut out = faces.to_vec();
    out.iter_mut().flatten().flatten().for_each(|p| *p = std::array::from_fn(|k| p[k] + by[k]));
    out
}

fn found(old: &[Vec<Quad>], new: &[Vec<Quad>]) -> Option<(V, Pairs)> {
    let (a, b) = (solid(old), solid(new));
    let (a, b) = ((&a.0, &a.1[..]), (&b.0, &b.1[..]));
    shift::find(a, b, &pair(a, b).expect("both tile"))
}

#[test]
fn a_part_that_only_moved_is_laid_back_on_itself() {
    let old = block(0.0, 12.0, Some([10.0, 50.0, 10.0, 30.0, 4.0]));
    let by = [1.25, -3.0, 0.5];
    let (got, pairs) = found(&old, &slid(&old, by)).expect("a move");
    assert!(len(sub(got, by)) < 1e-9, "{got:?}");
    assert_eq!(pairs, (0..old.len() as u32).map(Ok).collect::<Pairs>());
    assert!(found(&old, &old).is_none(), "a part that stands did not move");
}

/// A block that grew at both ends: a move to either side explains it as well
/// as the other, so neither is taken.
#[test]
fn a_block_that_grew_about_its_middle_did_not_move() {
    let old = block(0.0, 12.0, None);
    let mut new = old.clone();
    new.iter_mut().flatten().flatten().for_each(|p| p[0] = if p[0] > 30.0 { 65.0 } else { -5.0 });
    assert_eq!(found(&old, &new), None);
}
