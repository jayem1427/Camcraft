//! The MCP tools of linked SolidCraft sketches (`crate::part_sketch`):
//! `list_design_sketches` reads what a model's design file holds, and
//! `link_sketches` puts chosen ones into a setup through the undoable
//! `LinkSketches`. A linked sketch is a profile: `list_features` gives its
//! chains, `set_operation_geometry` picks them, `delete_profile` removes it.
//!
//! Provenance: our own tool surface over this repo's `LinkSketches` command;
//! no HSMWorks material consulted.

use super::setup_tools::{cmd_err, obj};
use super::tools::{opt_str, req_str, Tool};
use crate::commands::LinkSketches;
use crate::geometry::design_sketches::DesignSketches;
use crate::part_sketch;
use crate::script::{dxf, Env};

use serde_json::{json, Map, Value};

pub(super) const TOOLS: &[Tool] = &[
    Tool {
        name: "list_design_sketches",
        description: "Read the sketches in the SolidCraft design file (.sc) a model is linked to: each with its id, its name, its plane in the model's own frame (origin, x_dir, y_dir, mm), its closed and open chains, the construction curves left out, its extents in the plane, and linked_as, the profiles it is already linked as. unusable names each sketch that cannot be read, and why. Splines, conics and ellipses are laid as arcs within 0.001 mm; lines, arcs and circles are exact. Changes nothing. Refused by name: a model with no link to a .sc file, a file that is gone, a file saved again since the model was read (import it again first).",
        schema: s_list,
        run: list,
    },
    Tool {
        name: "link_sketches",
        description: "Link sketches of a model's SolidCraft design into a setup (the active one by default) as profiles that lie on the part, each in the plane and at the height it was drawn. sketches names them by name or by id, as list_design_sketches gives them. The profile moves with the part, not with the stock; list_features gives its chains, and the 2D operations and the include / exclude boundaries take them as they take a DXF profile's. A sketch whose plane is not square to the tool axis in the setup is linked and drawn, but refused by name when an operation is to cut it. When the design file is saved and the model is imported again, the linked sketches and the picks on them follow in the same undo step; a pick whose curves are gone is named and refused at generation. One undo step for all. Refused by name: what list_design_sketches refuses, an unknown setup, a sketch the design does not hold or that cannot be read, a name that fits two sketches, a sketch the setup has already.",
        schema: s_link,
        run: link,
    },
];

fn s_list() -> Value {
    obj(json!({ "model": { "type": "string", "description": "A model that was imported from a SolidCraft design." } }), &["model"])
}

fn s_link() -> Value {
    obj(
        json!({
            "model": { "type": "string", "description": "A model that was imported from a SolidCraft design." },
            "sketches": { "type": "array", "items": { "type": ["string", "integer"] }, "minItems": 1,
                "description": "The sketches to link, by name or by id." },
            "setup": { "type": "string", "description": "The setup that gets them; omitted: the active setup." }
        }),
        &["model", "sketches"],
    )
}

fn list(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let model = req_str(a, "model")?;
    let w = env.session.world();
    let design = part_sketch::read(w, model, env.session.path())?;
    let linked = part_sketch::of_model(w, model);
    let rows: Vec<Value> = design
        .sketches
        .iter()
        .map(|s| {
            let chains = s.data.chains();
            let as_profiles: Vec<&String> = linked
                .iter()
                .filter(|(_, l)| l.part.as_deref().is_some_and(|p| p.feature == s.feature))
                .map(|(name, _)| name)
                .collect();
            json!({
                "id": s.feature,
                "name": s.name,
                "plane": { "origin": s.plane.origin, "x_dir": s.plane.x_dir, "y_dir": s.plane.y_dir },
                "chains": { "closed": chains.closed.len(), "open": chains.open.len(), "rejected": chains.rejected.len() },
                "construction": s.construction,
                "bounds": s.data.bounds().map(|(lo, hi)| json!({ "min": [lo.x, lo.y], "max": [hi.x, hi.y] })),
                "linked_as": as_profiles,
            })
        })
        .collect();
    let unusable: Vec<Value> =
        design.unusable.iter().map(|s| json!({ "id": s.feature, "name": s.name, "why": s.why })).collect();
    Ok(json!({ "model": model, "sketches": rows, "unusable": unusable }))
}

fn link(env: &mut Env, a: &Map<String, Value>) -> Result<Value, String> {
    let model = req_str(a, "model")?;
    let w = env.session.world();
    let design = part_sketch::read(w, model, env.session.path())?;
    let Some(Value::Array(asked)) = a.get("sketches") else {
        return Err("\"sketches\" must be a list of sketch names or ids".into());
    };
    let features = asked.iter().map(|v| feature(&design, v)).collect::<Result<Vec<_>, _>>()?;
    let cmd = LinkSketches::new(w, model, opt_str(a, "setup")?, &design, &features).map_err(cmd_err)?;
    let names: Vec<String> = cmd.names().map(str::to_owned).collect();
    env.session.execute(cmd);
    let profiles: Vec<Value> = names.iter().filter_map(|n| dxf::profile_view(env.session.world(), n)).collect();
    Ok(json!({ "model": model, "profiles": profiles }))
}

/// A sketch named by its id or its name. An unusable one gets its id too, so
/// the command can say why it is refused.
fn feature(design: &DesignSketches, asked: &Value) -> Result<u64, String> {
    if let Some(id) = asked.as_u64() {
        return Ok(id);
    }
    let Some(name) = asked.as_str() else {
        return Err(format!("\"sketches\" takes sketch names or ids, got {asked}"));
    };
    let usable = design.sketches.iter().filter(|s| s.name == name).map(|s| s.feature);
    let unusable = design.unusable.iter().filter(|s| s.name == name).filter_map(|s| s.feature);
    let hits: Vec<u64> = usable.chain(unusable).collect();
    match hits.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!("the design has no sketch named '{name}' - list_design_sketches gives its sketches")),
        _ => Err(format!("{} sketches of the design are named '{name}' - give an id", hits.len())),
    }
}
