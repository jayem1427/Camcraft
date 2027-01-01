//! B16: the slope range of 3D Finish (`slope_from` and `slope_to`), measured
//! on the path with the drop-cutter of the parent module.
//!
//! Provenance: see the parent module. No vendor material consulted.

use camcraft_app::project;

use super::*;

const BALL_STEP: f64 = 0.5;
/// At most this much (mm) stands on a plane that was cut, and at least
/// `UNCUT` everywhere on one that no pass rode.
const FINISHED: f64 = 0.1;
const UNCUT: f64 = 0.25;

/// The planes of `SLOPES` in `cut` are finished and the others untouched.
fn assert_cut_only(path: &Toolpath, cut: &[usize], what: &str) {
    let tips = tips(path);
    let gouge = deepest_gouge(&SLOPES, BALL, &tips);
    assert!(gouge <= TOL, "{what}: cuts {gouge:.4} mm into the part");
    for (i, (deg, _)) in SLOPES.0.iter().enumerate() {
        let (least, most) = left_on(&SLOPES, BALL, &tips, i);
        if cut.contains(&i) {
            assert!(most <= FINISHED, "{what}: plane {i} at {deg} degrees must be cut, {most:.3} mm is left");
        } else {
            assert!(least >= UNCUT, "{what}: plane {i} at {deg} degrees must not be cut, only {least:.3} mm is left");
        }
    }
}

/// A ball-nose Parallel with the rings on, limited to `from`..`to` degrees.
fn ranged(from: f64, to: f64) -> Value {
    let mut patch = lines(&SLOPES, BALL_STEP);
    (patch["waterlines"], patch["slope_from"], patch["slope_to"]) = (json!(true), json!(from), json!(to));
    patch
}

#[test]
fn want_b16_a_shallow_range_cuts_the_shallow_planes_only() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    let made = create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &ranged(0.0, 30.0));
    assert!(made.is_ok(), "B16 slope range 0 to 30: {made:?}");
    let (path, warns) = generate(&world, &mut h);
    assert_cut_only(&path, &[0, 1, 4], "0 to 30 degrees");
    // The planes outside the range are not this pass's rest.
    assert_posts(&world, &warns, "0 to 30 degrees");
}

/// The range crosses 45 degrees: lines cut the 40 degree plane and rings the
/// 55 degree one, in one operation.
#[test]
fn want_b16_a_steep_range_cuts_the_steep_planes_only() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    let made = create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &ranged(30.0, 90.0));
    assert!(made.is_ok(), "B16 slope range 30 to 90: {made:?}");
    let (path, warns) = generate(&world, &mut h);
    assert_cut_only(&path, &[2, 3], "30 to 90 degrees");
    assert_posts(&world, &warns, "30 to 90 degrees");
}

#[test]
fn want_b16_a_range_that_is_not_one_is_refused_by_name() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    let whole = create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &ranged(0.0, 90.0));
    assert!(whole.is_ok(), "B16 slope range 0 to 90: {whole:?}");
    for (from, to) in [(50.0, 20.0), (30.0, 30.0), (-1.0, 45.0), (0.0, 91.0)] {
        let why = edit(&world, &mut h, &json!({ "slope_from": from, "slope_to": to })).expect_err("not a range");
        assert!(why.to_lowercase().contains("slope"), "{from} to {to}: {why}");
    }
}

/// With no range the split at 45 degrees is the only slope rule, as before,
/// and 0 to 90 in words is the same path and the same stamp.
#[test]
fn b16_no_range_is_the_path_of_before() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &lines(&SLOPES, BALL_STEP)).expect("a ball-nose");
    let (path, warns) = generate(&world, &mut h);
    assert_cut_only(&path, &[0, 1, 2, 4], "waterlines off");
    assert_posts(&world, &warns, "waterlines off");
    edit(&world, &mut h, &json!({ "waterlines": true })).expect("rings on");
    let (path, warns) = generate(&world, &mut h);
    assert_cut_only(&path, &[0, 1, 2, 3, 4], "waterlines on");
    assert_posts(&world, &warns, "waterlines on");
    assert!(!path.notes.iter().any(|n| n.contains("slope range")), "{:?}", path.notes);
}

/// What the ball's contact is on at each tip: the planes that it touches.
fn touched(tip: &Point3) -> Vec<usize> {
    let line = SLOPES.profile();
    let (cx, cz) = (tip.x, tip.z + R);
    let d: Vec<f64> = line.windows(2).map(|w| {
        let ((ax, az), (bx, bz)) = (w[0], w[1]);
        let (ux, uz) = (bx - ax, bz - az);
        let t = (((cx - ax) * ux + (cz - az) * uz) / (ux * ux + uz * uz)).clamp(0.0, 1.0);
        (cx - ax - t * ux).hypot(cz - az - t * uz)
    }).collect();
    let near = d.iter().copied().fold(f64::INFINITY, f64::min);
    (0..d.len()).filter(|&i| d[i] <= near + 0.05 && near < R + 0.02).collect()
}

/// How far (mm) the contact of the ball with its tip at `t` is from plane `i`.
fn contact_gap(t: &Point3, i: usize) -> f64 {
    let line = SLOPES.profile();
    let foot = |p: (f64, f64), w: &[(f64, f64)]| {
        let ((ax, az), (ux, uz)) = (w[0], (w[1].0 - w[0].0, w[1].1 - w[0].1));
        let k = (((p.0 - ax) * ux + (p.1 - az) * uz) / (ux * ux + uz * uz)).clamp(0.0, 1.0);
        let q = (ax + k * ux, az + k * uz);
        (q, (p.0 - q.0).hypot(p.1 - q.1))
    };
    let c = (t.x, t.z + R);
    let contact = line.windows(2).map(|w| foot(c, w)).min_by(|a, b| a.1.total_cmp(&b.1)).expect("a plane").0;
    foot(contact, &line[i..i + 2]).1
}

/// Each pattern cuts by the contact: a tip that touches one plane touches one
/// of the range, the planes of the range get finished, and the program posts.
#[test]
fn b16_each_pattern_keeps_to_the_range() {
    let of = |from: f64, to: f64| (0..SLOPES.0.len()).filter(|&i| SLOPES.0[i].0 >= from && SLOPES.0[i].0 <= to).collect::<Vec<_>>();
    for pattern in ["parallel", "parallel_multi", "waterline", "scallop", "radial", "spiral", "contour", "steep_shallow", "ramp", "morph_spiral"] {
        for (from, to) in [(0.0, 30.0), (30.0, 90.0)] {
            let (world, mut h) = finish_world(&SLOPES, BALL);
            let mut patch = ranged(from, to);
            patch["pattern"] = json!(pattern);
            if let Err(why) = create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &patch) {
                panic!("{pattern}: {why}");
            }
            let (path, warns) = generate(&world, &mut h);
            let cut = of(from, to);
            let tips = tips(&path);
            assert!(!tips.is_empty(), "{pattern} {from} to {to}");
            assert!(deepest_gouge(&SLOPES, BALL, &tips) <= TOL, "{pattern}");
            // The end faces are vertical ground: a ball near their edge is beside them.
            for t in tips.iter().filter(|t| t.y.abs() < HALF_Y - 1.5 && t.x.abs() < SLOPES.length() * 0.5 - 1.5) {
                let on = touched(t);
                // The pass runs on by one line past a limit, at most the ball's radius.
                let beside = cut.iter().any(|&i| contact_gap(t, i) <= 1.5);
                assert!(on.is_empty() || beside || on.iter().any(|i| cut.contains(i)), "{pattern} {from} to {to}: {t:?} is on {on:?}");
            }
            assert!(path.notes.iter().any(|n| n.contains("slope range")), "{pattern}: {:?}", path.notes);
            assert!(blocking(&warns).is_empty(), "{pattern} {from} to {to}: {:?}", blocking(&warns));
            // Waterline alone cuts no flat ground, with a range or without.
            for &i in cut.iter().filter(|i| pattern != "waterline" || SLOPES.0[**i].0 > 0.0) {
                let left = left_on(&SLOPES, BALL, &tips, i).1;
                assert!(left <= FINISHED, "{pattern} {from} to {to}: {left:.3} mm is left on plane {i}");
            }
        }
    }
}

/// The picks of the faces that hold planes `of`.
fn faces(world: &World, of: &[usize]) -> SrcRef {
    let e = model::find_by_name(world, "part").expect("part");
    let features = model::features_of(world, &e).expect("features");
    // `Part::mesh` writes eight facets for each plane, its top two first.
    let id = |plane: usize| features.faces.iter().find(|f| f.facets.contains(&(8 * plane as u32))).expect("a face").id;
    SrcRef::Selection(of.iter().map(|&i| GeoSel { entity: "part".into(), feature: FeatureSel::Face(id(i)) }).collect())
}

/// The workaround is to pick the faces by hand. For shallow ground with the
/// rings off it gives what the 0 to 30 degree range must give, so that want
/// test can be met on this part. With the rings on, or for steep ground, it
/// spills: picks hold the tool's centre within a radius of the faces, and do
/// not read where the ball touches. A slope range must read the contact.
#[test]
fn today_b16_picked_faces_hold_a_shallow_pass_and_spill_on_a_steep_one() {
    let run = |of: &[usize], rings: bool| {
        let (world, mut h) = finish_world(&SLOPES, BALL);
        let mut patch = lines(&SLOPES, BALL_STEP);
        patch["waterlines"] = json!(rings);
        create(&world, &mut h, OpType::Finish3D, BALL, faces(&world, of), &patch).expect("picked faces");
        let (path, warns) = generate(&world, &mut h);
        assert_posts(&world, &warns, "picked faces");
        path
    };
    assert_cut_only(&run(&[0, 1, 4], false), &[0, 1, 4], "shallow faces, rings off");
    for (of, spilled) in [(&[0, 1, 4][..], 3), (&[2, 3][..], 1)] {
        let tips = tips(&run(of, true));
        let (least, _) = left_on(&SLOPES, BALL, &tips, spilled);
        println!("picked planes {of:?}: {least:.3} mm is left on plane {spilled}, which was not picked");
        assert!(least < UNCUT, "{of:?}: {least}");
    }
}

/// Ground outside the range gives no finding, also where two kept parts of a
/// path stand on each side of it; a cusp in the range is still a finding.
#[test]
fn b16_findings_are_about_the_ground_of_the_range() {
    let scallops = |patch: &Value| {
        let (world, mut h) = finish_world(&SLOPES, BALL);
        create(&world, &mut h, OpType::Finish3D, BALL, model_src(), patch).expect("made");
        let (_, warns) = generate(&world, &mut h);
        assert_posts(&world, &warns, "a cusp is a note");
        warns.iter().filter(|w| matches!(w, Warning::Scallop { .. })).count()
    };
    for (from, to) in [(0.0, 90.0), (50.0, 90.0), (0.0, 30.0), (30.0, 90.0)] {
        let mut rings = ranged(from, to);
        rings["pattern"] = json!("waterline");
        assert_eq!(scallops(&rings), 0, "{from} to {to}: fine rings");
        if from < 45.0 {
            let mut wide = ranged(from, to);
            (wide["stepover"], wide["waterlines"]) = (json!(2.0), json!(false));
            assert_eq!(scallops(&wide), 1, "{from} to {to}: lines 2 mm apart");
        }
    }
}

/// A range that holds no ground of the part is an error by name, and each
/// option that would cut past the range is refused.
#[test]
fn b16_nothing_drops_the_range() {
    let (world, mut h) = finish_world(&CONVEX, BALL);
    create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &ranged(70.0, 80.0)).expect("made");
    let why = GenerateOperation::new(&world, OP).err().expect("no ground at 70 to 80").to_string();
    assert!(why.contains("slope range 70 to 80"), "{why}");
    edit(&world, &mut h, &json!({ "slope_from": 0.0, "slope_to": 30.0, "boundary_pass": true })).expect("edit");
    let why = GenerateOperation::new(&world, OP).err().expect("a boundary pass").to_string();
    assert!(why.contains("boundary pass") && why.contains("slope range"), "{why}");

    let (world, mut h) = finish_world(&CONVEX, FLAT);
    let mut patch = waterline(&CONVEX);
    patch["slope_to"] = json!(30.0);
    create(&world, &mut h, OpType::Finish3D, FLAT, model_src(), &patch).expect("made");
    let why = GenerateOperation::new(&world, OP).err().expect("a flat end mill").to_string();
    assert!(why.contains("slope range"), "{why}");
}

/// The file states a range only when there is one, under a version that an
/// older release refuses, and reads it back.
#[test]
fn b16_the_file_keeps_the_range_under_its_own_version() {
    assert_eq!(project::FINISH_SLOPE_PROJECT_VERSION, 122);
    for (patch, limits) in [(json!({}), None), (json!({ "slope_from": 40.0 }), Some((40.0, 90.0))), (json!({ "slope_to": 35.5 }), Some((0.0, 35.5)))] {
        let (world, mut h) = finish_world(&SLOPES, BALL);
        create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &lines(&SLOPES, BALL_STEP)).expect("made");
        edit(&world, &mut h, &patch).expect("edit");
        let text = project::save_text(&world).expect("save");
        let doc: Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(text.contains("slope_from") || text.contains("slope_to"), limits.is_some());
        assert_eq!(doc["version"] == json!(122), limits.is_some(), "{}", doc["version"]);
        let back = new_world();
        project::open(&back, &text).expect("open");
        let op = model::find_by_name(&back, OP).and_then(|e| model::operation_of(&back, &e)).expect("the operation");
        let camcraft_app::operation::OpParams::Finish3D { slope_from, slope_to, .. } = op.params else { panic!("a 3D Finish") };
        assert_eq!((slope_from, slope_to), limits.unwrap_or((0.0, 90.0)));
    }
}

/// An edit of the range makes the path stale.
#[test]
fn b16_the_range_is_in_the_stamp() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &lines(&SLOPES, BALL_STEP)).expect("made");
    generate(&world, &mut h);
    assert!(posting::post_setup_unwritten(&world).is_ok());
    edit(&world, &mut h, &json!({ "slope_to": 30.0 })).expect("a range");
    assert!(posting::post_setup_unwritten(&world).is_err(), "the path of every slope is stale");
}
