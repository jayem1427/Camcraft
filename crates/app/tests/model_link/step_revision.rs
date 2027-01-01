//! A STEP part comes back with one dimension changed: which picks does an
//! operation keep? A pick's id hashes its exact geometry, so a revision loses
//! the ids of every face it touches. The `.sc` route then follows SolidCraft's
//! face names (`follow`, `chain_follow`); a STEP file has none, so a pick
//! follows the surface its face lies on (`geometry::surface_match`). These
//! tests run the real linked-file route (`LinkedModelUpdate`): first which ids
//! are lost, then which picks follow, that none lands on another feature, and
//! that the import names each pick it lost.
//! Provenance: our own plate (`step_part`) over our own commands.

use std::collections::BTreeSet;
use std::path::PathBuf;

use flecs_ecs::prelude::World;

use camcraft_app::commands::{CreateOperation, GenerateOperation, History, ImportModel, LinkedModelUpdate};
use camcraft_app::geometry::feature;
use camcraft_app::operation::{HeightReference, OpStatus};
use camcraft_app::pick::{self, EdgeUnit, FeaturePick, PickTarget};
use camcraft_app::posting;

use super::area_support::{
    AreaControls, FeatureSel, GeoSel, Height, OpParams, Side, SrcRef, TOOL, contour, model, op, operation, pocket, world_with,
};
use super::step_part::{Export, Plate, step_text};

const PART: &str = "plate";
const OP: &str = "op1";

/// Every pick the map follows: eight flat faces, the hole's wall, four edges
/// and two corners.
const PICKS: [&str; 15] = [
    "floor", "top", "ledge", "left", "riser", "right", "front", "back", "hole wall", "hole rim", "ledge outer edge", "ledge inner edge",
    "top far edge", "near corner", "far corner",
];

/// A linked file on disk, a document that holds it, and its history.
struct Job {
    dir: PathBuf,
    world: World,
    history: History,
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Job {
    fn new(tag: &str, plate: &Plate) -> Self {
        let dir = std::env::temp_dir().join(format!("camcraft-step-revision-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(dir.join("plate.step"), step_text(plate, Export::default())).expect("write the part");
        let import = ImportModel::new(&dir.join("plate.step")).expect("the plate imports");
        assert_eq!(import.hole(), None, "the plate is a closed solid");
        assert!(import.brep_faces().is_some(), "a STEP import has its B-rep face table");
        Job { world: world_with(Some(import), 0.0, 20.0), history: History::default(), dir }
    }

    /// Save the revision over the linked file and import it again, as the
    /// file watch does. Returns the phrase the window shows, and the pick
    /// report of the import answer.
    fn revise(&mut self, plate: &Plate, export: Export) -> (String, Option<serde_json::Value>) {
        let path = self.dir.join("plate.step");
        std::fs::write(&path, step_text(plate, export)).expect("write the revision");
        let import = ImportModel::new(&path).expect("the revision imports");
        let plan = LinkedModelUpdate::new(&self.world, &import, &path, None).expect("a plan").expect("the model is linked to the file");
        assert_eq!(plan.names(), [PART]);
        let out = (plan.summary(), plan.picks());
        self.history.execute(&self.world, plan.into_command());
        out
    }

    fn status(&self) -> OpStatus {
        operation::status_of(&self.world, &model::find_by_name(&self.world, OP).expect("the operation"))
    }

    fn create(&mut self, feature: FeatureSel, params: OpParams) {
        let create = CreateOperation::new(&self.world, OP, TOOL, source(feature), params).expect("the operation");
        self.history.execute(&self.world, create);
    }
}

fn source(feature: FeatureSel) -> SrcRef {
    SrcRef::Selection(vec![GeoSel { entity: PART.into(), feature }])
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

/// The pick a click on the named feature of `plate` stores, found by where
/// the feature lies. `None` when the plate does not have it in one piece.
fn pick_of(world: &World, plate: &Plate, what: &str) -> Option<FeatureSel> {
    let graph = pick::graph_of(world, PART).expect("the plate has a pick graph");
    let f = &graph.features;
    let o = plate.origin;
    let (x0, x1, xs) = (o[0], o[0] + plate.length, o[0] + plate.step);
    let (z0, zl, zh) = (o[2], o[2] + plate.ledge, o[2] + plate.height);
    // A flat face: the axis of its plane and where the plane stands. The sign
    // of `Face::normal` does not say which side the material is on.
    let flat = |axis: usize, at: f64| {
        let mut found = f.faces.iter().filter(|face| {
            near(face.normal[axis].abs(), 1.0) && face.loops.iter().flat_map(|l| &l.verts).all(|&v| near(f.verts[v as usize][axis], at))
        });
        let face = found.next()?;
        assert!(found.next().is_none(), "one face at {at} on axis {axis}");
        Some(FeatureSel::Face(face.id))
    };
    // An edge whose two ends hold `at`, in the unit a plain click takes.
    let edge = |at: &dyn Fn([f64; 3]) -> bool| {
        let found = graph.edges.iter().copied().find(|&e| graph.edge_ends(e).is_some_and(|(a, b)| at(a) && at(b)))?;
        let click = FeaturePick { entity: PART.into(), target: PickTarget::Edge { edge: found }, at: [0.0; 3], surface: None };
        pick::selection_of(&graph, &click, EdgeUnit::Chain)
    };
    let corner = |at: [f64; 3]| graph.points.iter().find(|p| (0..3).all(|k| near(p.at[k], at[k]))).map(|p| FeatureSel::Vertex(p.id));
    let (hx, hy, d) = plate.holes[0];
    let on_wall = |p: [f64; 3]| ((p[0] - o[0] - hx).hypot(p[1] - o[1] - hy) - d / 2.0).abs() < 1e-3;
    match what {
        "floor" => flat(2, z0),
        "top" => flat(2, zh),
        "ledge" => flat(2, zl),
        "left" => flat(0, x0),
        "riser" => flat(0, xs),
        "right" => flat(0, x1),
        "front" => flat(1, o[1]),
        "back" => flat(1, o[1] + plate.width),
        "hole wall" => graph.faces.iter().find_map(|w| match w.sel {
            Some(FeatureSel::Patch(id)) => {
                let patch = feature::patches(f).into_iter().find(|p| p.id == id)?;
                let mut verts = f.faces.iter().filter(|x| patch.faces.contains(&x.id)).flat_map(|x| &x.loops).flat_map(|l| &l.verts);
                verts.all(|&v| on_wall(f.verts[v as usize])).then_some(FeatureSel::Patch(id))
            }
            _ => None,
        }),
        "hole rim" => edge(&|p| near(p[2], zh) && on_wall(p)),
        "ledge outer edge" => edge(&|p| near(p[0], x0) && near(p[2], zl)),
        "ledge inner edge" => edge(&|p| near(p[0], xs) && near(p[2], zl)),
        "top far edge" => edge(&|p| near(p[0], x1) && near(p[2], zh)),
        "near corner" => corner([x0, o[1], z0]),
        "far corner" => corner([x1, o[1] + plate.width, zh]),
        other => panic!("no pick is named {other}"),
    }
}

/// Is the stored pick still in the model?
fn stands(world: &World, pick: &FeatureSel) -> bool {
    operation::selection_z_range(world, None, &source(pick.clone())).is_ok()
}

/// Revise a fresh base plate and give the picks whose id is lost. An id that
/// stands must still be the pick of the same named feature.
fn lost_after(tag: &str, next: &Plate, export: Export) -> BTreeSet<&'static str> {
    let base = Plate::base();
    let mut job = Job::new(tag, &base);
    let before = PICKS.map(|what| (what, pick_of(&job.world, &base, what).unwrap_or_else(|| panic!("{what}: in the base plate"))));
    assert!(before.iter().all(|(_, pick)| stands(&job.world, pick)), "every pick stands before the revision");
    job.revise(next, export);
    let mut lost = BTreeSet::new();
    for (what, pick) in before {
        if stands(&job.world, &pick) {
            assert_eq!(Some(&pick), pick_of(&job.world, next, what).as_ref(), "{tag}: the pick of {what} now names another feature");
        } else {
            lost.insert(what);
        }
    }
    lost
}

fn set(names: &[&'static str]) -> BTreeSet<&'static str> {
    names.iter().copied().collect()
}

#[test]
fn the_same_part_exported_again_keeps_every_pick() {
    let export = Export { first_id: 5000, reversed: true };
    assert_eq!(lost_after("again", &Plate::base(), export), set(&[]));
}

#[test]
fn a_hole_change_loses_the_hole_and_both_faces_it_goes_through() {
    let touched = set(&["floor", "top", "hole wall", "hole rim"]);
    let moved = Plate { holes: vec![(45.0, 20.0, 10.0)], ..Plate::base() };
    assert_eq!(lost_after("hole-moved", &moved, Export::default()), touched);
    let wider = Plate { holes: vec![(42.0, 20.0, 11.0)], ..Plate::base() };
    assert_eq!(lost_after("hole-wider", &wider, Export::default()), touched);
    // A new hole elsewhere leaves the old hole's wall and rim, but not the faces.
    let added = Plate { holes: vec![(42.0, 20.0, 10.0), (28.0, 10.0, 5.0)], ..Plate::base() };
    assert_eq!(lost_after("hole-added", &added, Export::default()), set(&["floor", "top"]));
}

#[test]
fn a_longer_part_loses_every_face_that_reaches_the_moved_end() {
    let longer = Plate { length: 70.0, ..Plate::base() };
    assert_eq!(
        lost_after("longer", &longer, Export::default()),
        set(&["floor", "top", "right", "front", "back", "top far edge", "far corner"])
    );
}

#[test]
fn a_height_change_loses_the_face_that_moved_and_every_wall_beside_it() {
    let thicker = Plate { height: 15.0, ..Plate::base() };
    assert_eq!(
        lost_after("thicker", &thicker, Export::default()),
        set(&["top", "riser", "right", "front", "back", "hole wall", "hole rim", "top far edge", "far corner"])
    );
    let ledge = Plate { ledge: 7.0, ..Plate::base() };
    assert_eq!(
        lost_after("ledge", &ledge, Export::default()),
        set(&["ledge", "left", "riser", "front", "back", "ledge outer edge", "ledge inner edge"])
    );
}

/// The same shape, with its CAD origin 1 mm along X: nothing of it changed,
/// and nothing is kept. A sketch centred on the origin does this to a part
/// whenever its length changes.
#[test]
fn a_moved_cad_origin_loses_every_pick() {
    let shifted = Plate { origin: [1.0, 0.0, 0.0], ..Plate::base() };
    assert_eq!(lost_after("origin", &shifted, Export::default()), set(&PICKS));
}

/// The lost pick is refused by name at generate and the operation is Stale,
/// so nothing wrong posts, and the re-import names the pick. The operation
/// gets no review line: nothing in it changed.
#[test]
fn a_lost_step_pick_blocks_the_operation_and_the_import_names_it() {
    // TOOL is a 10 mm end mill, so the hole here is 16 mm wide.
    let base = Plate { holes: vec![(42.0, 20.0, 16.0)], ..Plate::base() };
    let mut job = Job::new("report", &base);
    job.create(pick_of(&job.world, &base, "hole rim").expect("the rim"), contour(12.0, 8.0, Side::Inside));
    job.history.execute(&job.world, GenerateOperation::new(&job.world, OP).expect("the rim cuts"));
    assert_eq!(job.status(), OpStatus::Ok);

    let (phrase, picks) = job.revise(&Plate { holes: vec![(45.0, 20.0, 16.0)], ..Plate::base() }, Export::default());
    assert_eq!(job.status(), OpStatus::Stale);
    let entity = model::find_by_name(&job.world, OP).expect("the operation");
    let why = operation::stale_reason(&job.world, &entity).expect("a reason");
    assert!(why.contains("edge chain") && why.contains("no longer exists"), "{why}");
    let refusal = GenerateOperation::new(&job.world, OP).err().map(|e| e.to_string()).expect("generate refuses a lost pick");
    assert!(refusal.contains("no longer"), "{refusal}");
    assert!(posting::verification_gate(&job.world).iter().any(|p| p.contains(OP)), "the post waits");

    let picks = picks.expect("the import answer names the lost pick");
    assert_eq!(picks["followed"], serde_json::json!([]));
    assert_eq!(picks["lost"].as_array().map(Vec::len), Some(1));
    assert_eq!((&picks["lost"][0]["operation"], &picks["lost"][0]["pick"]), (&OP.into(), &"edge".into()));
    assert!(phrase.contains("1 pick could not follow: edge in '"), "{phrase}");
    assert!(model::operation_meta_of(&job.world, &entity).needs_review.is_empty());
    assert!(job.history.undo(&job.world));
    assert_eq!(job.status(), OpStatus::Ok, "undo brings the old part, the pick and the path back");
}

/// The report and the model agree: with one operation on each pick, the
/// import names the operations whose pick is gone, each once, and no other.
/// The edge picks are made in every unit a click takes.
#[test]
fn the_import_names_exactly_the_picks_that_are_gone() {
    use super::source_names::{land_op, src_of};
    let base = Plate::base();
    for (tag, next) in [
        ("names-same", Plate::base()),
        ("names-hole", Plate { holes: vec![(45.0, 20.0, 11.0)], ..Plate::base() }),
        ("names-longer", Plate { length: 70.0, ..Plate::base() }),
        ("names-ledge", Plate { ledge: 7.0, ..Plate::base() }),
        ("names-origin", Plate { origin: [1.0, 0.0, 0.0], ..Plate::base() }),
    ] {
        let mut job = Job::new(tag, &base);
        let mut picks: Vec<(String, FeatureSel)> =
            PICKS.iter().map(|what| ((*what).to_owned(), pick_of(&job.world, &base, what).expect("in the base plate"))).collect();
        let graph = pick::graph_of(&job.world, PART).expect("a pick graph");
        for &edge in &graph.edges {
            for unit in [EdgeUnit::Run, EdgeUnit::Segment] {
                let click = FeaturePick { entity: PART.into(), target: PickTarget::Edge { edge }, at: [0.0; 3], surface: None };
                picks.push((format!("edge {edge} {unit:?}"), pick::selection_of(&graph, &click, unit).expect("an edge pick")));
            }
        }
        for (key, pick) in &picks {
            land_op(&job.world, key, op(source(pick.clone()), pocket(10.0, 5.0), AreaControls::default()));
        }
        let (_, report) = job.revise(&next, Export::default());
        let gone: BTreeSet<String> =
            picks.iter().filter(|(key, _)| !stands(&job.world, &src_of(&job.world, key)[0].feature)).map(|(key, _)| key.clone()).collect();
        let lost = report.map_or_else(Vec::new, |r| r["lost"].as_array().cloned().unwrap_or_default());
        let named: BTreeSet<String> = lost.iter().filter_map(|r| r["operation"].as_str().map(str::to_owned)).collect();
        assert_eq!(named, gone, "{tag}");
        assert_eq!(lost.len(), gone.len(), "{tag}: each once");
        assert_eq!(gone.is_empty(), matches!(tag, "names-same" | "names-origin"), "{tag}");
    }
}

/// A height follows the part when it is measured from the model, or from a
/// pick that stands. A fixed height does not move, and a height from a lost
/// pick has no value.
#[test]
fn a_height_from_the_model_follows_and_a_fixed_height_stays() {
    let base = Plate::base();
    let mut job = Job::new("heights", &base);
    let (ledge, top) = (pick_of(&job.world, &base, "ledge").expect("ledge"), pick_of(&job.world, &base, "top").expect("top"));
    let z = |world: &World, from: HeightReference, pick: &FeatureSel| {
        operation::resolve_height(world, None, Some(&source(pick.clone())), Height::of(from, 0.0))
    };
    let fixed = |world: &World| operation::resolve_height(world, None, None, Height::fixed(12.0));
    assert_eq!(z(&job.world, HeightReference::TopOfModel, &ledge), Some(12.0));
    assert_eq!(z(&job.world, HeightReference::TopOfSelection, &top), Some(12.0));
    job.revise(&Plate { height: 15.0, ..Plate::base() }, Export::default());
    assert_eq!(z(&job.world, HeightReference::TopOfModel, &ledge), Some(15.0));
    assert_eq!(z(&job.world, HeightReference::BottomOfModel, &ledge), Some(0.0));
    assert_eq!(z(&job.world, HeightReference::TopOfStock, &ledge), Some(20.0), "a box stock keeps its size");
    assert_eq!(z(&job.world, HeightReference::TopOfSelection, &ledge), Some(6.0));
    assert_eq!(z(&job.world, HeightReference::TopOfSelection, &top), None, "no height from a lost pick");
    assert_eq!(fixed(&job.world), Some(12.0), "a typed Z does not know that the top is at 15 now");
}

// ---- picks that follow their surface ------------------------------------

/// What a revision did to one pick on each named feature.
struct Outcome {
    /// The picks that now name the same feature of the new plate.
    kept: BTreeSet<&'static str>,
}

/// Revise a base plate that has one operation on each pick. Each pick must
/// then name the same feature of the new plate, or stand as it was and be
/// reported lost: never another feature.
fn outcome(tag: &str, base: &Plate, next: &Plate) -> Outcome {
    use super::source_names::{land_op, review_of, src_of};
    let mut job = Job::new(tag, base);
    let before = PICKS.map(|what| (what, pick_of(&job.world, base, what).unwrap_or_else(|| panic!("{what}: in the old plate"))));
    for (what, pick) in &before {
        land_op(&job.world, what, op(source(pick.clone()), pocket(10.0, 5.0), AreaControls::default()));
    }
    let (_, report) = job.revise(next, Export { first_id: 900, reversed: true });
    let keys = |list: &str| -> BTreeSet<String> {
        let rows = report.as_ref().and_then(|r| r[list].as_array()).cloned().unwrap_or_default();
        rows.iter().filter_map(|r| r["operation"].as_str().map(str::to_owned)).collect()
    };
    let (followed, lost) = (keys("followed"), keys("lost"));
    let mut kept = BTreeSet::new();
    for (what, pick) in &before {
        let now = src_of(&job.world, what)[0].feature.clone();
        let want = pick_of(&job.world, next, what);
        if want.as_ref() == Some(&now) {
            // A part that grew downward reads as one that moved. A pick that
            // did not move with it is then in doubt, also where it is right.
            if lost.contains(*what) {
                assert!(review_of(&job.world, what).iter().any(|l| l.contains("pick again")), "{tag}: {what} is there, yet it is reported lost");
            } else {
                kept.insert(*what);
            }
        } else {
            assert_eq!(&now, pick, "{tag}: the pick of {what} went to another feature in {next:?}");
            // An id is the exact geometry, so an edge that another one now
            // covers exactly still stands. That is the rule of the id, before
            // any follow; where the part moved it is known to be wrong, and
            // the operation asks for a new pick.
            let asks = review_of(&job.world, what).iter().any(|l| l.contains("pick again"));
            assert_eq!(asks, lost.contains(*what) && stands(&job.world, &now), "{tag}: {what}");
            assert!(lost.contains(*what) || stands(&job.world, &now), "{tag}: {what} is lost and not reported");
        }
        assert_eq!(followed.contains(*what), &now != pick, "{tag}: {what}");
        let asks = review_of(&job.world, what).iter().any(|l| l.contains("followed its surface"));
        assert_eq!(asks, &now != pick, "{tag}: a pick that followed asks for a review: {what}");
    }
    Outcome { kept }
}

fn lost_of(o: &Outcome) -> BTreeSet<&'static str> {
    PICKS.iter().copied().filter(|what| !o.kept.contains(what)).collect()
}

#[test]
fn step_picks_follow_a_hole_change() {
    let base = Plate::base();
    let moved = Plate { holes: vec![(45.0, 20.0, 10.0)], ..Plate::base() };
    assert_eq!(lost_of(&outcome("f-moved", &base, &moved)), set(&["hole wall", "hole rim"]));
    let wider = Plate { holes: vec![(42.0, 20.0, 11.0)], ..Plate::base() };
    assert_eq!(lost_of(&outcome("f-wider", &base, &wider)), set(&["hole wall", "hole rim"]));
    let added = Plate { holes: vec![(42.0, 20.0, 10.0), (28.0, 10.0, 5.0)], ..Plate::base() };
    assert_eq!(lost_of(&outcome("f-added", &base, &added)), set(&[]));
}

#[test]
fn step_picks_follow_a_size_change() {
    let base = Plate::base();
    let longer = Plate { length: 70.0, ..Plate::base() };
    assert_eq!(lost_of(&outcome("f-longer", &base, &longer)), set(&["right", "top far edge", "far corner"]));
    let thicker = Plate { height: 15.0, ..Plate::base() };
    assert_eq!(lost_of(&outcome("f-thicker", &base, &thicker)), set(&["top", "hole rim", "top far edge", "far corner"]));
    let ledge = Plate { ledge: 7.0, ..Plate::base() };
    assert_eq!(lost_of(&outcome("f-ledge", &base, &ledge)), set(&["ledge", "ledge outer edge", "ledge inner edge"]));
}

/// The edits that lay one feature where another was: a ledge at the height
/// of the old top with the step moved under it, a part that moved down by its
/// own ledge, a hole at the place of its neighbour, and sizes at random.
/// `outcome` refuses a pick that lands on another feature in any of them.
#[test]
fn no_step_pick_follows_to_another_feature() {
    let base = Plate::base();
    let mut n = 0;
    let mut check = |old: &Plate, next: Plate| {
        outcome(&format!("wrong-{n}"), old, &next);
        n += 1;
    };
    for step in [20.0, 35.0, 50.0, 55.0, 58.0] {
        check(&base, Plate { step, ledge: 12.0, height: 18.0, holes: vec![(59.0, 20.0, 1.0)], ..Plate::base() });
        check(&base, Plate { step, ledge: 12.0, height: 12.5, length: 75.0, holes: vec![(68.0, 20.0, 8.0)], ..Plate::base() });
    }
    for z in [-12.0, -6.0, 6.0, 12.0] {
        check(&base, Plate { origin: [0.0, 0.0, z], ..Plate::base() });
        check(&base, Plate { origin: [20.0, 0.0, z], ..Plate::base() });
        check(&base, Plate { origin: [0.0, 40.0, z], ..Plate::base() });
    }
    // The hole that is picked goes away, and its twin takes the first place.
    let pair = Plate { holes: vec![(42.0, 20.0, 10.0), (54.0, 20.0, 10.0)], ..Plate::base() };
    check(&pair, Plate { holes: vec![(54.0, 20.0, 10.0)], length: 65.0, ..Plate::base() });
    // A fixed sequence (a linear congruential generator), so a failure repeats.
    let mut seed = 0x2545_f491_u32;
    let mut pick = |from: &[f64]| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        from[(seed >> 16) as usize % from.len()]
    };
    for _ in 0..16 {
        let length = pick(&[50.0, 60.0, 66.0, 90.0]);
        let height = pick(&[8.0, 12.0, 13.0, 18.0]);
        let next = Plate {
            length,
            width: pick(&[40.0, 40.0, 30.0]),
            step: pick(&[10.0, 20.0, 32.0]),
            ledge: pick(&[4.0, 6.0, 7.0]),
            height,
            holes: vec![(pick(&[40.0, 42.0, 43.0]), 15.0 + pick(&[0.0, 5.0]), pick(&[10.0, 11.0]))],
            origin: [pick(&[0.0, 0.0, 10.0]), 0.0, pick(&[0.0, 0.0, -6.0, 6.0])],
        };
        check(&base, next);
    }
}

/// Real parts, with fillets, tapers and freeform faces: each face of a file
/// is paired with itself and never with another one. Every face that can be
/// compared is paired, except the thin turns of a modeled thread.
#[test]
fn the_faces_of_a_real_step_part_pair_with_themselves() {
    use camcraft_app::geometry::brep_faces::FaceSurface;
    use camcraft_geometry::surface_match::pair;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/models");
    for (file, least) in [
        ("plate/thread_plate.step", 0.4),
        ("edm/edm-test-taper.step", 1.0),
        ("fillet_corner.step", 1.0),
        ("filleted_block.step", 1.0),
        ("bar_cross_holes.step", 1.0),
        ("hole_on_pocket_wall.step", 1.0),
        ("hole_over_opening/d_bore_through.step", 1.0),
    ] {
        let import = ImportModel::new(&dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let (table, facets) = (import.brep_faces().expect("a face table"), import.mesh().facets.clone());
        let pairs = pair((&table, &facets), (&table, &facets)).expect("the table tiles the mesh");
        let wrong: Vec<_> = pairs.iter().enumerate().filter(|(i, to)| to.is_ok_and(|j| j as usize != *i)).collect();
        assert!(wrong.is_empty(), "{file}: {wrong:?}");
        let readable = table.faces.iter().filter(|f| !matches!(f.surface, FaceSurface::Spline | FaceSurface::Other)).count();
        let paired = pairs.iter().flatten().count();
        assert!(paired as f64 >= least * readable as f64, "{file}: {paired} of {readable} faces are paired");
    }
}

/// A pick that followed cuts the revised part once the user has looked, and
/// undo brings the old part, the old pick and its path back.
#[test]
fn an_operation_whose_step_pick_followed_waits_for_a_review_and_then_cuts() {
    use super::source_names::{review_of, src_of};
    use camcraft_app::commands::MarkOperationReviewed;
    let base = Plate::base();
    let mut job = Job::new("f-review", &base);
    let ledge = pick_of(&job.world, &base, "ledge").expect("the ledge");
    job.create(ledge.clone(), pocket(10.0, 6.0));
    job.history.execute(&job.world, GenerateOperation::new(&job.world, OP).expect("the ledge cuts"));
    let next = Plate { step: 24.0, ..Plate::base() };
    let (phrase, _) = job.revise(&next, Export::default());
    assert!(phrase.contains("1 pick followed to the same surface"), "{phrase}");
    let now = src_of(&job.world, OP)[0].feature.clone();
    assert_ne!(now, ledge);
    assert_eq!(Some(now), pick_of(&job.world, &next, "ledge"));
    assert_eq!(review_of(&job.world, OP).len(), 1);
    job.history.execute(&job.world, GenerateOperation::new(&job.world, OP).expect("the new ledge cuts"));
    assert!(!posting::verification_gate(&job.world).is_empty(), "the post waits for the review");
    job.history.execute(&job.world, MarkOperationReviewed::new(&job.world, OP).expect("reviewed"));
    assert!(review_of(&job.world, OP).is_empty());
    for _ in 0..3 {
        assert!(job.history.undo(&job.world));
    }
    assert_eq!(src_of(&job.world, OP)[0].feature, ledge);
    assert!(review_of(&job.world, OP).is_empty());
    assert_eq!(job.status(), OpStatus::Ok);
}

// ---- a part that moved from its CAD origin --------------------------------

#[test]
fn every_step_pick_moves_with_the_part() {
    let base = Plate::base();
    // The second move lays the ledge's edge on the top's, and the third lays
    // one hole on the other: the old ids stand there, and name other features.
    for by in [[1.0, 0.0, 0.0], [0.0, 0.0, -6.0], [-7.3, 2.4, 100.0]] {
        assert_eq!(lost_of(&outcome("s-moved", &base, &Plate { origin: by, ..Plate::base() })), set(&[]), "{by:?}");
    }
    let pair = Plate { holes: vec![(42.0, 20.0, 10.0), (54.0, 20.0, 10.0)], ..Plate::base() };
    let moved = Plate { origin: [12.0, 0.0, 0.0], ..pair.clone() };
    assert_eq!(lost_of(&outcome("s-pitch", &pair, &moved)), set(&[]));
}

/// A sketch that is centred on the origin moves the part when its size
/// changes. The features that kept their distance from one end move with it.
#[test]
fn step_picks_follow_a_part_that_moved_and_grew() {
    let next = Plate { length: 64.0, origin: [-2.0, 0.0, 0.0], ..Plate::base() };
    assert_eq!(lost_of(&outcome("s-grew", &Plate::base(), &next)), set(&["right", "top far edge", "far corner"]));
}

#[test]
fn the_import_says_how_far_the_part_moved() {
    use super::source_names::{land_op, review_of};
    let base = Plate::base();
    let mut job = Job::new("s-says", &base);
    let top = pick_of(&job.world, &base, "top").expect("the top");
    land_op(&job.world, OP, op(source(top), pocket(10.0, 5.0), AreaControls::default()));
    let (phrase, picks) = job.revise(&Plate { origin: [0.0, 2.5, 0.0], ..Plate::base() }, Export::default());
    assert!(phrase.contains("the part moved by X 0.000 Y 2.500 Z 0.000 mm"), "{phrase}");
    assert_eq!(picks.expect("a report")["moved"], "X 0.000 Y 2.500 Z 0.000");
    let asks = review_of(&job.world, OP);
    assert!(asks.len() == 1 && asks[0].contains("the work offset"), "{asks:?}");
}
