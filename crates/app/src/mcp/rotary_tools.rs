//! The MCP raised-rotary tools (#821): read the stack a setup's rotary
//! stands on (its subplates and the plates under them) and the
//! `nose_to_axis` the index-swing check judges with, and state (or clear)
//! the setup's own measured figure - `SetSetupNoseToAxis`, the very
//! undoable command the setup's Machine page queues, one History step.
//!
//! Provenance: our own tool surface over `rotary_stack` and the setup
//! command.

use serde_json::{Map, Value, json};

use super::setup_tools::{cmd_err, obj, setup_or_active};
use super::tools::{Tool, req_str};
use crate::commands::{DrillAngles, SetSetupIndex, SetSetupNoseToAxis, SetSetupWcsFromPivot};
use crate::posting::swing_pivot;
use crate::rotary_stack::{self, Rise};
use crate::script::{Env, fnum};
use crate::{hole_angles, setup_index};

pub(super) const TOOLS: &[Tool] = &[
    Tool { name: "get_rotary_stack", description: "Read how a setup's rotary is raised (#821): the rotary subplates in the setup and every plate under each (top down, with thicknesses), the setup's stated nose_to_axis if any, and the machine's work-turning rotaries' nose_to_axis - the figures the index-swing check judges with (the stated figure wins; else the machine's less the tallest stack). `refused` names why the check cannot judge (an imported plate with no stated thickness under a subplate, a stated figure that is no length).", schema: s_get, run: get_rotary_stack },
    Tool { name: "set_setup_nose_to_axis", description: "State a setup's own spindle-nose-to-rotary-centerline figure, mm, measured on the stack the rotary stands on (a subplate on a fixture plate) - it wins over the machine file's figure less the stack. null clears it. One undoable step; a figure that is not a length over zero (or over 5000 mm) is refused.", schema: s_set, run: set_setup_nose_to_axis },
    Tool { name: "set_setup_wcs_from_pivot", description: "State where a setup's WCS origin is from the point its work-turning rotary pivots about (#5455): [x, y, z] in mm along the document axes, the WCS origin less a point of the rotary's line (for two rotaries that turn the work, the point where their lines meet). [0, 0, 0] states that the origin is on the pivot. The index-swing check then measures what the work sweeps, and the tool tip's height, about that pivot. A post with no tool tip control turns the program about the work offset, so it refuses a tilted operation of a setup whose figure is off the rotary's line (#9837). null clears it: the post then refuses a setup whose rotary the swing checks judge, naming it (rotary pivot not stated, #6522). One undoable step; a coordinate that is not finite (or past 100000 mm) and a call that changes nothing are refused. get_rotary_stack reads it back as stated_wcs_from_pivot.", schema: s_set_pivot, run: set_setup_wcs_from_pivot },
    Tool { name: "set_setup_index", description: "Hold a setup in the clamping of another one, turned by the machine's rotary: `base` is the setup that clamps the part, `angle` the word that the control reads (G0 A90 is 90). The part turns in the setup, so each operation that needs no tilt of its own works there (Drill, Bore, Thread, 3D Pocket, 3D Finish and the 2D kinds), and the program turns the rotary in place of a stop for a re-clamp. Make the setup with its datum from `base` first (one machine, post, work offset and WCS origin; the origin is on the rotary's line). The axis, the sense and the travel come from the machine file; a machine with more than one rotary, or one that tilts the tool, is refused. `rotary` may be left out. angle null clears it: the part stays as it is turned. One undoable step. The post must read the angle (LinuxCNC does), else the program is refused.", schema: s_set_index, run: set_setup_index },
    Tool { name: "drill_other_angles", description: "Drill the holes of each other angle that the machine's rotary reaches with one Drill, Bore or Thread operation. The holes of the operation say which diameters to take (run detect_holes first). For each angle with such a hole it makes the setup that the rotary turns to that angle (set_setup_index), or takes the one that stands, and a line: an operation with the holes of that angle. A line reads its tool and settings from the first operation, so edit the first one and generate each line again. A through hole is drilled from one side. A hole that starts inside the part (the far wall of a cross bore) and has its head pocket on the other side leaves the list of the operation and goes to the angle where it opens; a plain one stays. Run it again after the part changed: a line that still fits is not touched. clear: true takes the lines out (the setups stay). Answers with the lines, with `skipped` (each angle outside the rotary's travel) and with `notes` (each hole that changed its operation or opens on the other side too). One undoable step.", schema: s_drill_angles, run: drill_other_angles },
];

fn rise_view(env: &Env, setup: Option<&str>) -> Value {
    let machine: Vec<Value> = crate::machine::of_setup(env.session.world(), setup)
        .1
        .map(|m| {
            m.axes
                .iter()
                .filter(|a| a.rotary && a.turns_part == Some(true))
                .map(|a| json!({ "rotary": a.name, "nose_to_axis": a.nose_to_axis.map(fnum) }))
                .collect()
        })
        .unwrap_or_default();
    let mut out = json!({
        "setup": setup,
        "stated_nose_to_axis": rotary_stack::stated(env.session.world(), setup).map(fnum),
        "stated_wcs_from_pivot": swing_pivot::stated(env.session.world(), setup).map(|v| json!([fnum(v[0]), fnum(v[1]), fnum(v[2])])),
        "machine_rotaries": machine,
        "stack": null, "refused": null,
    });
    match rotary_stack::rise(env.session.world(), setup) {
        Rise::Table | Rise::Stated(_) => {}
        Rise::Stack(s) => {
            out["stack"] = json!({
                "thickness": fnum(s.thickness),
                "layers": s.layers.iter().map(|(n, t)| json!({ "fixture": n, "thickness": fnum(*t) })).collect::<Vec<_>>(),
            });
        }
        Rise::Refused(why) => out["refused"] = json!(why),
    }
    out
}

fn get_rotary_stack(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let setup = setup_or_active(env, a)?;
    Ok(rise_view(env, setup.as_deref()))
}

fn set_setup_nose_to_axis(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let setup = req_str(a, "setup")?.to_owned();
    let next = match a.get("nose_to_axis") {
        None => return Err("\"nose_to_axis\" is required: a number of mm, or null to clear".into()),
        Some(Value::Null) => None,
        Some(v) => Some(v.as_f64().ok_or("\"nose_to_axis\" must be a number of mm or null")?),
    };
    let cmd = SetSetupNoseToAxis::new(env.session.world(), &setup, next).map_err(cmd_err)?;
    env.session.execute(cmd);
    Ok(rise_view(env, Some(&setup)))
}

fn set_setup_wcs_from_pivot(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    const WHAT: &str = "\"wcs_from_pivot\" must be [x, y, z] in mm, or null to clear";
    let setup = req_str(a, "setup")?.to_owned();
    let next = match a.get("wcs_from_pivot") {
        None => return Err(format!("\"wcs_from_pivot\" is required: {WHAT}")),
        Some(Value::Null) => None,
        Some(v) => Some(serde_json::from_value::<[f64; 3]>(v.clone()).map_err(|_| WHAT.to_owned())?),
    };
    let cmd = SetSetupWcsFromPivot::new(env.session.world(), &setup, next).map_err(cmd_err)?;
    env.session.execute(cmd);
    Ok(rise_view(env, Some(&setup)))
}

fn set_setup_index(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let setup = req_str(a, "setup")?.to_owned();
    let world = env.session.world();
    let angle = match a.get("angle") {
        None => return Err("\"angle\" is required: degrees, or null to clear".into()),
        Some(Value::Null) => None,
        Some(v) => Some(v.as_f64().ok_or("\"angle\" must be a number of degrees or null")?),
    };
    let cmd = match angle {
        None => SetSetupIndex::clear(world, &setup),
        Some(deg) => {
            let offer = setup_index::offer(world, &setup);
            let given = |key: &str| a.get(key).and_then(Value::as_str).map(str::to_owned);
            let base = given("base").or_else(|| offer.as_ref().map(|o| o.0.clone())).ok_or("\"base\" is required: the setup that clamps the part")?;
            let rotary = given("rotary")
                .or_else(|| offer.map(|o| o.1))
                .ok_or("the machine states no lone rotary that turns the part - name one in \"rotary\"")?;
            SetSetupIndex::new(world, &setup, &base, &rotary, deg)
        }
    }
    .map_err(cmd_err)?;
    env.session.execute(cmd);
    let world = env.session.world();
    Ok(match setup_index::of(world, Some(&setup)) {
        Some(t) => json!({ "setup": setup, "base": setup_index::clamping(world, &setup), "rotary": t.rotary, "angle": fnum(t.angle_deg) }),
        None => json!({ "setup": setup, "base": null, "rotary": null, "angle": null }),
    })
}

fn drill_other_angles(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let name = req_str(a, "name")?.to_owned();
    let world = env.session.world();
    let clear = match a.get("clear") {
        None | Some(Value::Null) => false,
        Some(v) => v.as_bool().ok_or("\"clear\" must be true or false")?,
    };
    let cmd = if clear { DrillAngles::clear(world, &name) } else { DrillAngles::new(world, &name) }.map_err(cmd_err)?;
    let (skipped, notes) = cmd.plan().map(|p| (p.skipped.clone(), p.notes.clone())).unwrap_or_default();
    env.session.execute(cmd);
    let world = env.session.world();
    let lines: Vec<Value> = hole_angles::lines_of(world, &name)
        .into_iter()
        .filter_map(|(line, e)| {
            let op = crate::model::operation_of(world, &e)?;
            let angle = setup_index::of(world, op.setup.as_deref()).map_or(0.0, |t| t.angle_deg);
            Some(json!({ "operation": line, "setup": op.setup, "angle": fnum(angle), "holes": hole_angles::holes(&op.params).map_or(0, Vec::len) }))
        })
        .collect();
    Ok(json!({ "operation": name, "lines": lines, "skipped": skipped, "notes": notes }))
}

fn s_drill_angles() -> Value {
    obj(
        json!({
            "name": { "type": "string", "description": "The Drill, Bore or Thread operation." },
            "clear": { "type": "boolean", "description": "true takes the other angles out." }
        }),
        &["name"],
    )
}

fn s_set_index() -> Value {
    obj(
        json!({
            "setup": { "type": "string", "description": "The setup that the rotary turns." },
            "base": { "type": "string", "description": "The setup that clamps the part; defaults to the one before `setup`." },
            "rotary": { "type": "string", "description": "The rotary's name in the machine file (A, B, C); defaults to the machine's one rotary." },
            "angle": { "type": ["number", "null"], "description": "The angle word, degrees; null clears it." }
        }),
        &["setup", "angle"],
    )
}

fn s_set_pivot() -> Value {
    obj(
        json!({
            "setup": { "type": "string", "description": "The setup's name." },
            "wcs_from_pivot": { "type": ["array", "null"], "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "The WCS origin less the rotary pivot, [x, y, z] in mm along the document axes; null clears it." }
        }),
        &["setup", "wcs_from_pivot"],
    )
}

fn s_get() -> Value {
    obj(json!({ "setup": { "type": "string", "description": "The setup; defaults to the active one." } }), &[])
}

fn s_set() -> Value {
    obj(
        json!({
            "setup": { "type": "string", "description": "The setup's name." },
            "nose_to_axis": { "type": ["number", "null"], "description": "Spindle nose to the rotary's centerline, mm, as measured on this setup's stack; null clears it." }
        }),
        &["setup", "nose_to_axis"],
    )
}
