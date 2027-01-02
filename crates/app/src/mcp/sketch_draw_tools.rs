//! The MCP tool of sketches drawn by hand (`crate::hand_sketch`): `draw_sketch`
//! through `AddHandSketch` and `EditHandSketch`. Each call is one History step,
//! and every refusal is the command's own text.
//!
//! Provenance: our own tool surface over this repo's commands; no vendor
//! material consulted.

use super::setup_tools::{cmd_err, obj};
use super::tools::{Tool, opt_str};
use crate::commands::{AddHandSketch, EditHandSketch};
use crate::script::{Env, dxf};

use camcraft_sketcher::{self as sketcher, Editor, Reference, Sketch, Snap, Vec2};
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub(super) const TOOLS: &[Tool] = &[
    Tool {
        name: "draw_sketch",
        description: "Draw a sketch by numbers, or change one: the same sketch that the user draws in the window with the Sketch tools, with its constraints and sizes. It lies on the top of a setup's stock with its zero under the work origin, so its X and Y are the program's. Where that is not so (the work zero moved later, or there is none that looks straight down), zero_note says where the work zero is. Every 2D operation takes it as a profile. shapes are added in order, in mm: {\"line\": {\"from\": [x, y], \"to\": [x, y]}}, {\"rectangle\": {\"from\", \"to\"}}, {\"circle\": {\"center\", \"diameter\"}}, {\"arc\": {\"from\", \"to\", \"through\"}}, {\"slot\": {\"from\", \"to\", \"width\"}}; an end that is on an end, a middle or a curve that is there already is joined to it. fillets rounds corners: [{\"at\": [x, y], \"radius\"}]. With sketch, an existing sketch is changed: remove takes curves away by id, sizes sets sizes by id, and the picks of the operations follow their curves (lost names the operations whose pick is gone, other_side the ones whose Auto side now cuts on the other side of a line). The reply's sketch lists the curves and the sizes with their ids. One undo step. Refused by name, and nothing changes: no stock, nothing to cut, a shape of no size, a size that does not fit the others, a name in use.",
        schema: s_sketch,
        run: sketch,
    },
];

fn placed(env: &Env, name: &str) -> Result<Value, String> {
    let w = env.session.world();
    let mut out = dxf::profile_view(w, name).ok_or_else(|| format!("'{name}' is not a profile"))?;
    let (entity, profile) = crate::sketch::find(w, name).ok_or_else(|| format!("'{name}' is not a profile"))?;
    let at = crate::model::transform_of(w, &entity).unwrap_or_default();
    if let Some(note) = crate::hand_sketch::zero_note(w, profile.setup.as_deref(), at, crate::units::Unit::Millimeters) {
        out["zero_note"] = json!(note);
    }
    Ok(out)
}

/// A shape of `draw_sketch`, mm.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum ShapeArg {
    Line { from: [f64; 2], to: [f64; 2] },
    Rectangle { from: [f64; 2], to: [f64; 2] },
    Circle { center: [f64; 2], diameter: f64 },
    Arc { from: [f64; 2], to: [f64; 2], through: [f64; 2] },
    Slot { from: [f64; 2], to: [f64; 2], width: f64 },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FilletArg {
    at: [f64; 2],
    radius: f64,
}

fn s_sketch() -> Value {
    obj(
        json!({
            "shapes": { "type": "array", "items": { "type": "object" }, "description": "The shapes to add, in order." },
            "fillets": { "type": "array", "items": { "type": "object" }, "description": "Corners to round, after the shapes: [{\"at\": [x, y], \"radius\"}]." },
            "sketch": { "type": "string", "description": "An existing sketch to change; omitted: a new one." },
            "remove": { "type": "array", "items": { "type": "string" }, "description": "With sketch: the ids of curves to take away, before the shapes." },
            "sizes": { "type": "object", "description": "With sketch: a new value for sizes by id, mm or degrees." },
            "name": { "type": "string", "description": "A new sketch's name; omitted: \"Sketch\", made unique." },
            "setup": { "type": "string", "description": "The setup whose stock takes a new sketch; omitted: the active setup." }
        }),
        &[],
    )
}

fn list<T: serde::de::DeserializeOwned>(a: &Map<String, Value>, key: &str) -> Result<Vec<T>, String> {
    match a.get(key).filter(|v| !v.is_null()) {
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("\"{key}\" is not usable: {e}")),
        None => Ok(Vec::new()),
    }
}

/// The place `p`, on what the sketch has there.
fn at(ed: &Editor, p: [f64; 2]) -> Result<Snap, String> {
    let p = Vec2::new(p[0], p[1]);
    if !(p.x.is_finite() && p.y.is_finite()) {
        return Err("a place is not two numbers".into());
    }
    Ok(sketcher::snap(ed.sketch(), &Reference::default(), p, 1e-3, None, None))
}

fn add_shape(ed: &mut Editor, shape: &ShapeArg) -> Result<(), String> {
    match *shape {
        ShapeArg::Line { from, to } => {
            let (a, b) = (at(ed, from)?, at(ed, to)?);
            let straight = from[0] == to[0] || from[1] == to[1];
            ed.edit(|sk| sketcher::line(sk, &a, &b, straight)).map(|_| ())
        }
        ShapeArg::Rectangle { from, to } => {
            let (a, b) = (at(ed, from)?, at(ed, to)?);
            ed.edit(|sk| sketcher::rectangle(sk, &a, &b, false)).map(|_| ())
        }
        ShapeArg::Circle { center, diameter } => {
            let c = at(ed, center)?;
            let rim = Snap::free(c.at + Vec2::new(diameter / 2.0, 0.0));
            ed.edit(|sk| sketcher::circle(sk, &c, &rim)).map(|_| ())
        }
        ShapeArg::Arc { from, to, through } => {
            let (a, b, via) = (at(ed, from)?, at(ed, to)?, at(ed, through)?);
            ed.edit(|sk| sketcher::arc_three(sk, &a, &b, via.at)).map(|_| ())
        }
        ShapeArg::Slot { from, to, width } => {
            let (a, b) = (at(ed, from)?, at(ed, to)?);
            ed.edit(|sk| sketcher::slot(sk, &a, &b, width)).map(|_| ())
        }
    }
}

fn sketch(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let w = env.session.world();
    let old = opt_str(a, "sketch")?;
    let start = match old {
        Some(name) => crate::sketch::find(w, name)
            .and_then(|(_, s)| s.hand.map(|h| h.sketch.clone()))
            .ok_or_else(|| format!("'{name}' is not a sketch drawn in CamCraft"))?,
        None => Sketch::new(),
    };
    let mut ed = Editor::new(start);
    let remove: Vec<String> = list(a, "remove")?;
    let gone: Vec<sketcher::Ent> = remove
        .iter()
        .map(|id| ed.sketch().curve_index(id).map(sketcher::Ent::Curve).ok_or_else(|| format!("the sketch has no curve {id}")))
        .collect::<Result<_, _>>()?;
    ed.delete(&gone, &[])?;
    for (i, shape) in list::<ShapeArg>(a, "shapes")?.iter().enumerate() {
        add_shape(&mut ed, shape).map_err(|why| format!("shape {}: {why}", i + 1))?;
    }
    for f in list::<FilletArg>(a, "fillets")? {
        let p = at(&ed, f.at)?.point.ok_or_else(|| format!("there is no corner at {:?}", f.at))?;
        ed.edit(|sk| sketcher::fillet(sk, p, f.radius))?;
    }
    if let Some(sizes) = a.get("sizes").and_then(Value::as_object) {
        ed.edit(|sk| {
            for (id, v) in sizes {
                let v = v.as_f64().ok_or_else(|| format!("the size {id} is not a number"))?;
                let c = sk.constraints.iter_mut().find(|c| c.id == *id && c.kind.is_dimension()).ok_or_else(|| format!("the sketch has no size {id}"))?;
                let v = sketcher::angle_of(&c.kind, v);
                c.kind.set_value(v);
            }
            Ok(())
        })?;
    }
    let drawn = ed.sketch().clone();
    let w = env.session.world();
    if let Some(name) = old {
        let cmd = EditHandSketch::new(w, name, drawn).map_err(cmd_err)?;
        let (lost, other_side) = (cmd.lost().to_vec(), cmd.other_side().to_vec());
        env.session.execute(cmd);
        let mut out = placed(env, name)?;
        out["lost"] = json!(lost);
        out["other_side"] = json!(other_side);
        return Ok(out);
    }
    let setup = opt_str(a, "setup")?.map(str::to_owned).or_else(|| crate::setup::active(w));
    let place = crate::hand_sketch::place(w, setup.as_deref())?;
    let cmd = AddHandSketch::new(w, setup.as_deref(), place, drawn, opt_str(a, "name")?).map_err(cmd_err)?;
    let name = cmd.name().to_owned();
    env.session.execute(cmd);
    placed(env, &name)
}
