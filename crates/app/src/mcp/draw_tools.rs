//! The MCP tools of profiles that CamCraft draws from a part (`crate::drawn`):
//! `draw_on_part` through `DrawOnPart`, `redraw_on_part` through
//! `RedrawOnPart`, and `add_spiral_cut` through `AddSpiralCut`. Each is one
//! History step, and every refusal is the command's own text.
//!
//! Provenance: our own tool surface over this repo's commands; no vendor
//! material consulted.

use super::edit::{patched, seed};
use super::setup_tools::{cmd_err, obj};
use super::tools::{Tool, opt_str, req_str};
use crate::commands::{AddHandSketch, AddSpiralCut, DrawOnPart, EditHandSketch, RedrawOnPart};
use crate::drawn::{DrawShape, DrawSpec};
use crate::model;
use crate::operation::{OpType, free_name, seed_for_tool};
use crate::project::DrawSpecDto;
use crate::script::{Env, dxf};

use camcraft_sketcher::{self as sketcher, Editor, Reference, Sketch, Snap, Vec2};
use serde::Deserialize;
use serde_json::{Map, Value, json};

const DRAWING_HELP: &str = "What to draw, in mm: {\"shape\": \"spiral\", \"model\", \"depth\", \"tool\", \"stepover\", \"stock_to_leave\" (default 0), \"climb\" (default true)} or {\"shape\": \"outline\", \"model\", \"depth\", \"distance\"} (distance outside the part; less than 0 is inside). depth is under the top of the stock: what of the part stands above it is what is drawn round.";

pub(super) const TOOLS: &[Tool] = &[
    Tool {
        name: "draw_on_part",
        description: "Draw a profile from a part, on the top face of a setup's stock - the active setup by default. \"spiral\" is the path of the tool's centre that clears the stock round the outside of the part: it starts off the stock, comes in by stepover with each round and ends with one whole round at stock_to_leave. It goes round the convex hull of the part, so the load never goes over the stepover; drawn.note says how much stays uncut in the hollows. Cut it with a 2D Contour on the picked chain (add_spiral_cut adds both). \"outline\" is the part's outer outline at a distance, for a contour or a boundary. When the part, the stock or the tool changes, the profile is out of date: every operation on it goes stale and is refused by name until redraw_on_part. One undo step. Refused by name: a setup with no stock, nothing of the part above the depth, a bad number, a name in use.",
        schema: s_draw,
        run: draw,
    },
    Tool {
        name: "redraw_on_part",
        description: "Draw a profile of draw_on_part or add_spiral_cut again: from the part, the stock and the tool as they are now, and with new numbers when drawing is given (the same shape, model and tool). Operations keep their picks when the drawing is one line, and a contour that went to the drawing's depth goes to the new one. They go stale. One undo step. Refused by name: an unknown name, a profile that was not drawn from a part, another shape, model or tool, and what draw_on_part refuses.",
        schema: s_redraw,
        run: redraw,
    },
    Tool {
        name: "add_spiral_cut",
        description: "Clear the stock round the outside of a part: draw a spiral (as draw_on_part does, on the active setup's stock) and add the 2D Contour that cuts it with the spiral's tool, from the top of the stock to the depth, as one undo step. params is a patch over the 2D Contour defaults (stepdown, feed and so on); its top, bottom and stock_to_leave are set by the drawing. Not generated until generate runs. Refused by name, and nothing is placed: any refusal of draw_on_part or add_operation.",
        schema: s_cut,
        run: cut,
    },
    Tool {
        name: "draw_sketch",
        description: "Draw a sketch by numbers, or change one: the same sketch that the user draws in the window with the Sketch tools, with its constraints and sizes. It lies on the top of a setup's stock with its zero under the work origin, so its X and Y are the program's. Where that is not so (the work zero moved later, or there is none that looks straight down), zero_note says where the work zero is. Every 2D operation takes it as a profile. shapes are added in order, in mm: {\"line\": {\"from\": [x, y], \"to\": [x, y]}}, {\"rectangle\": {\"from\", \"to\"}}, {\"circle\": {\"center\", \"diameter\"}}, {\"arc\": {\"from\", \"to\", \"through\"}}, {\"slot\": {\"from\", \"to\", \"width\"}}; an end that is on an end, a middle or a curve that is there already is joined to it. fillets rounds corners: [{\"at\": [x, y], \"radius\"}]. With sketch, an existing sketch is changed: remove takes curves away by id, sizes sets sizes by id, and the picks of the operations follow their curves (lost names the operations whose pick is gone, other_side the ones whose Auto side now cuts on the other side of a line). The reply's sketch lists the curves and the sizes with their ids. One undo step. Refused by name, and nothing changes: no stock, nothing to cut, a shape of no size, a size that does not fit the others, a name in use.",
        schema: s_sketch,
        run: sketch,
    },
];

fn drawing_prop() -> Value {
    json!({ "type": "object", "description": DRAWING_HELP })
}

fn s_draw() -> Value {
    obj(
        json!({
            "drawing": drawing_prop(),
            "name": { "type": "string", "description": "The profile's name; omitted: \"Clearing spiral\" or \"Part outline\", made unique." },
            "setup": { "type": "string", "description": "The setup whose stock takes the profile; omitted: the active setup." }
        }),
        &["drawing"],
    )
}

fn s_redraw() -> Value {
    obj(
        json!({
            "name": { "type": "string", "description": "The profile's name (get_job lists it under \"profiles\" with its \"drawn\")." },
            "drawing": drawing_prop()
        }),
        &["name"],
    )
}

fn s_cut() -> Value {
    obj(
        json!({
            "drawing": drawing_prop(),
            "name": { "type": "string", "description": "The profile's name; omitted: \"Clearing spiral\", made unique." },
            "operation": { "type": "string", "description": "The operation's name; omitted: \"Contour<n>\", made unique." },
            "params": { "type": "object", "description": "A JSON merge patch over the 2D Contour defaults (e.g. stepdown, feed)." }
        }),
        &["drawing"],
    )
}

fn drawing(a: &Map<String, Value>) -> Result<Option<DrawSpec>, String> {
    let Some(v) = a.get("drawing").filter(|v| !v.is_null()) else { return Ok(None) };
    let dto: DrawSpecDto = serde_json::from_value(v.clone()).map_err(|e| format!("\"drawing\" is not usable: {e}"))?;
    Ok(Some(dto.into()))
}

fn placed(env: &Env, name: &str) -> Result<Value, String> {
    dxf::profile_view(env.session.world(), name).ok_or_else(|| format!("'{name}' is not a profile"))
}

fn draw(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let spec = drawing(a)?.ok_or("\"drawing\" is required")?;
    let cmd = DrawOnPart::new(env.session.world(), opt_str(a, "setup")?, &spec, opt_str(a, "name")?).map_err(cmd_err)?;
    let name = cmd.name().to_owned();
    env.session.execute(cmd);
    placed(env, &name)
}

fn redraw(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let name = req_str(a, "name")?;
    let cmd = RedrawOnPart::new(env.session.world(), name, drawing(a)?).map_err(cmd_err)?;
    env.session.execute(cmd);
    placed(env, name)
}

fn cut(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let w = env.session.world();
    let spec = drawing(a)?.ok_or("\"drawing\" is required")?;
    let DrawShape::Spiral { tool, .. } = &spec.shape else {
        return Err("add_spiral_cut takes a \"spiral\" drawing".into());
    };
    let operation = match opt_str(a, "operation")? {
        Some(n) => n.to_owned(),
        None => free_name(w, "Contour").ok_or_else(|| "no free name for Contour".to_owned())?,
    };
    let mut params = seed(OpType::Contour.ordinal());
    if let Some(t) = model::find_by_name(w, tool).and_then(|e| model::tool_of(w, &e)) {
        seed_for_tool(w, &mut params, &t);
    }
    if let Some(patch) = a.get("params") {
        params = patched(&params, patch)?;
    }
    let given = a.get("params").map(crate::open_feeds::named).unwrap_or_default();
    let cmd = AddSpiralCut::new(w, &spec, opt_str(a, "name")?, &operation, params, given).map_err(cmd_err)?;
    let profile = cmd.profile().to_owned();
    env.session.execute(cmd);
    let mut out = json!({ "operation": operation, "kind": "2D Contour", "status": "never" });
    out["profile"] = placed(env, &profile)?;
    super::edit::clearance_warning(env, &operation, &mut out);
    Ok(out)
}

/// A sketch drawn by hand as the reply gives it, with what is to be said of its zero.
fn hand_placed(env: &Env, name: &str) -> Result<Value, String> {
    let mut out = placed(env, name)?;
    let w = env.session.world();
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
        let mut out = hand_placed(env, name)?;
        out["lost"] = json!(lost);
        out["other_side"] = json!(other_side);
        return Ok(out);
    }
    let setup = opt_str(a, "setup")?.map(str::to_owned).or_else(|| crate::setup::active(w));
    let place = crate::hand_sketch::place(w, setup.as_deref())?;
    let cmd = AddHandSketch::new(w, setup.as_deref(), place, drawn, opt_str(a, "name")?).map_err(cmd_err)?;
    let name = cmd.name().to_owned();
    env.session.execute(cmd);
    hand_placed(env, &name)
}
