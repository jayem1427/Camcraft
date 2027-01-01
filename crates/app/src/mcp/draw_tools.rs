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
use crate::commands::{AddSpiralCut, DrawOnPart, RedrawOnPart};
use crate::drawn::{DrawShape, DrawSpec};
use crate::model;
use crate::operation::{OpType, free_name, seed_for_tool};
use crate::project::DrawSpecDto;
use crate::script::{Env, dxf};

use serde_json::{Map, Value, json};

const DRAWING_HELP: &str = "What to draw, in mm: {\"shape\": \"spiral\", \"model\", \"depth\", \"tool\", \"stepover\", \"stock_to_leave\" (default 0), \"climb\" (default true)} or {\"shape\": \"outline\", \"model\", \"depth\", \"distance\"} (distance outside the part; less than 0 is inside). depth is under the top of the stock: what of the part stands above it is what is drawn round.";

pub(super) const TOOLS: &[Tool] = &[
    Tool {
        name: "draw_on_part",
        description: "Draw a profile from a part, on the top face of a setup's stock - the active setup by default. \"spiral\" is the path of the tool's centre that clears the stock round the outside of the part: it starts off the stock, comes in by stepover with each round and ends with one whole round at stock_to_leave. It goes round the convex hull of the part, so the load never goes over the stepover; note says how much stays uncut in the hollows. Cut it with a 2D Contour on the picked chain (add_spiral_cut adds both). \"outline\" is the part's outer outline at a distance, for a contour or a boundary. When the part, the stock or the tool changes, the profile is out of date: every operation on it goes stale and is refused by name until redraw_on_part. One undo step. Refused by name: a setup with no stock, nothing of the part above the depth, a bad number, a name in use.",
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

fn placed(env: &Env, name: &str, note: Option<String>) -> Result<Value, String> {
    let mut out = dxf::profile_view(env.session.world(), name).ok_or_else(|| format!("'{name}' is not a profile"))?;
    out["note"] = json!(note);
    Ok(out)
}

fn draw(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let spec = drawing(a)?.ok_or("\"drawing\" is required")?;
    let cmd = DrawOnPart::new(env.session.world(), opt_str(a, "setup")?, &spec, opt_str(a, "name")?).map_err(cmd_err)?;
    let (name, note) = (cmd.name().to_owned(), cmd.note());
    env.session.execute(cmd);
    placed(env, &name, note)
}

fn redraw(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let name = req_str(a, "name")?;
    let cmd = RedrawOnPart::new(env.session.world(), name, drawing(a)?).map_err(cmd_err)?;
    let note = cmd.note();
    env.session.execute(cmd);
    placed(env, name, note)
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
    let (profile, note) = (cmd.profile().to_owned(), cmd.note().map(str::to_owned));
    env.session.execute(cmd);
    let mut out = json!({ "operation": operation, "kind": "2D Contour", "status": "never" });
    out["profile"] = placed(env, &profile, note)?;
    super::edit::clearance_warning(env, &operation, &mut out);
    Ok(out)
}
