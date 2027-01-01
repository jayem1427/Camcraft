//! A STEP part comes back with one dimension changed: which picks does an
//! operation keep? The `.sc` route follows SolidCraft's face names
//! (`follow`, `chain_follow`); a STEP file has none, so a pick lives only
//! while the geometry it hashes stands still. These pins are the map of that,
//! over the real linked-file route (`LinkedModelUpdate`): a pick survives or
//! it is lost, never a pick of a different feature, and the import names each
//! lost pick.
//!
//! The `#[ignore]`d tests at the end state the behaviour wanted instead. They
//! fail today; run them with `-- --ignored step_revision`.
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

/// Revise a fresh base plate and give the picks that are lost. A pick that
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
    use super::source_names::land_op;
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
        let gone: BTreeSet<String> = picks.iter().filter(|(_, pick)| !stands(&job.world, pick)).map(|(key, _)| key.clone()).collect();
        let lost = report.map_or_else(Vec::new, |r| r["lost"].as_array().cloned().unwrap_or_default());
        let named: BTreeSet<String> = lost.iter().filter_map(|r| r["operation"].as_str().map(str::to_owned)).collect();
        assert_eq!(named, gone, "{tag}");
        assert_eq!(lost.len(), gone.len(), "{tag}: each once");
        assert_eq!(gone.is_empty(), tag == "names-same", "{tag}");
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

// ---- the behaviour wanted: these fail today ------------------------------

/// Revise a base plate that has one operation on each pick, and give the
/// picks whose operation now names the same feature of the new plate.
fn followed_after(tag: &str, next: &Plate) -> BTreeSet<&'static str> {
    use super::source_names::{land_op, src_of};
    let base = Plate::base();
    let mut job = Job::new(tag, &base);
    for what in PICKS {
        let pick = pick_of(&job.world, &base, what).unwrap_or_else(|| panic!("{what}: in the base plate"));
        land_op(&job.world, what, op(source(pick), pocket(10.0, 5.0), AreaControls::default()));
    }
    job.revise(next, Export::default());
    let mut kept = BTreeSet::new();
    for what in PICKS {
        let want = pick_of(&job.world, next, what).unwrap_or_else(|| panic!("{what}: in the new plate"));
        if src_of(&job.world, what) == [GeoSel { entity: PART.into(), feature: want }] {
            kept.insert(what);
        }
    }
    kept
}

#[test]
#[ignore = "target A8: STEP picks do not follow a revision yet"]
fn target_step_picks_follow_a_hole_change() {
    let moved = Plate { holes: vec![(45.0, 20.0, 10.0)], ..Plate::base() };
    let kept = followed_after("target-hole", &moved);
    assert!(kept.is_superset(&set(&["floor", "top"])), "the faces beside the hole did not move: {kept:?}");
}

#[test]
#[ignore = "target A8: STEP picks do not follow a revision yet"]
fn target_step_picks_follow_a_size_change() {
    let longer = followed_after("target-longer", &Plate { length: 70.0, ..Plate::base() });
    assert!(longer.is_superset(&set(&["floor", "top", "front", "back"])), "their planes did not move: {longer:?}");
    let thicker = followed_after("target-thicker", &Plate { height: 15.0, ..Plate::base() });
    assert!(thicker.is_superset(&set(&["riser", "right", "front", "back", "hole wall"])), "their surfaces did not move: {thicker:?}");
}

#[test]
#[ignore = "target A8: STEP picks do not follow a revision yet"]
fn target_step_picks_follow_a_moved_cad_origin() {
    let shifted = Plate { origin: [1.0, 0.0, 0.0], ..Plate::base() };
    assert_eq!(followed_after("target-origin", &shifted), set(&PICKS));
}
