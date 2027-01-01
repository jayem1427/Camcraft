//! Document bridge for machine controller tool tables (#2566): routes
//! `.camtools`, PathPilot `.csv`, Hurco `.TCM` and LinuxCNC `.tbl` imports and exports
//! through one format-dispatched interface over `camcraft_tools::tool_table`
//! and `crate::tool_library`.
//!
//! Provenance: our own document-layer bridge over `camcraft_tools::tool_table`
//! and `tool_library`; no vendor library source consulted.

use std::path::Path;

use flecs_ecs::prelude::World;

pub use camcraft_tools::tool_table::{RowGauge, ToolTableEntry, ToolTableExportRow, ToolTableFormat, detect_format, parse_unit};

use crate::commands::{ImportMode, ImportTools};
use crate::model;
use crate::tool_body;
use crate::tool_library::{self, LibraryTool};
use crate::tool_numbers;
use crate::tools::Tool;
use crate::units::Unit;

#[path = "tool_table_gauge.rs"]
mod tool_table_gauge;

/// A library or table that was read.
#[derive(Debug, Clone, PartialEq)]
pub struct TableImport {
    pub format: ToolTableFormat,
    pub tools: Vec<LibraryTool>,
    /// The tools the file names and that cannot come in, a LinuxCNC line
    /// with no diameter. [`plan_import`] puts them in the import's report.
    pub left_out: Vec<String>,
}

/// Parse a tool library or controller tool table file into [`LibraryTool`] rows.
pub fn parse_import(
    text: &str,
    explicit_format: Option<ToolTableFormat>,
    path: &Path,
    unit: Unit,
    explicit_unit: bool,
) -> Result<TableImport, String> {
    let format = explicit_format
        .or_else(|| detect_format(path, Some(text)))
        .unwrap_or(ToolTableFormat::CamTools);
    let (entries, left_out) = match format {
        ToolTableFormat::CamTools => {
            if explicit_unit && unit != Unit::Millimeters {
                return Err("camtools format stores millimetres only, not inch".into());
            }
            return Ok(TableImport { format, tools: tool_library::parse_tool_library(text)?, left_out: Vec::new() });
        }
        ToolTableFormat::LinuxCnc => {
            let table = camcraft_tools::tool_table_linuxcnc::read(text, unit)?;
            (table.entries, table.left_out)
        }
        ToolTableFormat::PathPilot | ToolTableFormat::Hurco => {
            (camcraft_tools::tool_table::parse_controller_table(format, text, unit)?, Vec::new())
        }
    };
    let tools = entries
        .into_iter()
        .map(|e| LibraryTool { number: Some(e.number), ..LibraryTool::bare(e.name, e.tool) })
        .collect();
    Ok(TableImport { format, tools, left_out })
}

/// Plan the import of `table`, as `ImportTools::with_number_options` does.
/// The report names the tools left out. A replace is refused when there are
/// any: it would remove them from the document as tools the file lacks.
pub fn plan_import(
    world: &World,
    table: TableImport,
    mode: ImportMode,
    holders: bool,
    keep_file_numbers: bool,
) -> Result<ImportTools, String> {
    if mode == ImportMode::Replace && !table.left_out.is_empty() {
        return Err(camcraft_tools::tool_table_linuxcnc::no_diameter(&table.left_out));
    }
    ImportTools::with_number_options(world, table.tools, mode, holders, keep_file_numbers, false)
        .map(|c| c.leaving_out(table.left_out))
        .map_err(|e| e.to_string())
}

/// The unit of an export in `format`: the caller's explicit unit, else
/// millimetres for CamCraft's own format and the document's unit for the
/// machine tables. One rule for `cam.exportTools`, MCP and the UI (#6890).
#[must_use]
pub fn export_unit(format: ToolTableFormat, explicit: Option<Unit>, document: Unit) -> Unit {
    explicit.unwrap_or(match format {
        ToolTableFormat::CamTools => Unit::Millimeters,
        ToolTableFormat::PathPilot | ToolTableFormat::Hurco | ToolTableFormat::LinuxCnc => document,
    })
}

/// An export: its format, the file's text, and what the operator must know
/// about it (a LinuxCNC tool whose length the control must measure).
#[derive(Debug, Clone, PartialEq)]
pub struct TableExport {
    pub format: ToolTableFormat,
    pub text: String,
    pub notes: Vec<String>,
}

/// Write an export to `path`. A LinuxCNC table holds the only copy of the
/// measured lengths, so a write that fails leaves the old file whole.
pub fn write_export(path: &Path, out: &TableExport) -> Result<(), String> {
    crate::data_dir::check_written_size(path, out.text.len(), crate::data_dir::MAX_LIBRARY_BYTES)
        .map_err(|e| e.to_string())?;
    if out.format == ToolTableFormat::LinuxCnc {
        return crate::posting::write_whole(path, &out.text);
    }
    std::fs::write(path, &out.text).map_err(|e| e.to_string())
}

/// The library text of the document's tools for a file at `path`: the
/// explicit format, else the one `path` names, else `.camtools`; the unit
/// by [`export_unit`]. Shared by `cam.exportTools`, MCP and the UI.
///
/// A LinuxCNC table that exists at `path` holds the lengths the control
/// measured, so the export edits that table and never writes a new one over
/// it; a file there that is no such table refuses the export.
pub fn export_for_path(
    world: &World,
    path: &Path,
    explicit_format: Option<ToolTableFormat>,
    explicit_unit: Option<Unit>,
) -> Result<TableExport, String> {
    let format = explicit_format
        .or_else(|| detect_format(path, None))
        .unwrap_or(ToolTableFormat::CamTools);
    let unit = export_unit(format, explicit_unit, crate::units::of(world));
    if format == ToolTableFormat::LinuxCnc {
        let existing = existing_table(path)?;
        let merged = with_rows(world, |rows| camcraft_tools::tool_table_linuxcnc::merge(existing.as_deref(), rows, unit, explicit_unit.is_some()))?
            .map_err(|e| if existing.is_some() { format!("{}: {e}", path.display()) } else { e })?;
        return Ok(TableExport { format, text: merged.text, notes: merged.notes });
    }
    let text = export(world, format, unit)?;
    Ok(TableExport { format, text, notes: Vec::new() })
}

/// The text of the table at `path`, `None` when no file is there.
fn existing_table(path: &Path) -> Result<Option<String>, String> {
    let cannot = |e: &dyn std::fmt::Display| format!("cannot read the tool table {}: {e}", path.display());
    if !path.try_exists().map_err(|e| cannot(&e))? {
        return Ok(None);
    }
    crate::data_dir::read_bounded_text(path, crate::data_dir::MAX_LIBRARY_BYTES)
        .map(Some)
        .map_err(|e| cannot(&e))
}

/// [`parse_import`] with the document's unit when the caller names none.
/// Shared by `cam.importTools`, MCP and the UI (#6890).
pub fn parse_import_for(
    world: &World,
    text: &str,
    path: &Path,
    explicit_format: Option<ToolTableFormat>,
    explicit_unit: Option<Unit>,
) -> Result<TableImport, String> {
    let unit = explicit_unit.unwrap_or_else(|| crate::units::of(world));
    parse_import(text, explicit_format, path, unit, explicit_unit.is_some())
}

/// Export all document tools in `format` (`camtools`, `pathpilot`, `hurco` or `linuxcnc`).
pub fn export(world: &World, format: ToolTableFormat, unit: Unit) -> Result<String, String> {
    if format == ToolTableFormat::CamTools {
        if unit != Unit::Millimeters {
            return Err("camtools format exports millimetres only, not inch".into());
        }
        return tool_library::export_tool_library(world);
    }
    with_rows(world, |rows| camcraft_tools::tool_table::export_controller_table(format, rows, unit))?
}

/// Give `write` the document's tools as controller table rows, by number.
fn with_rows<T>(world: &World, write: impl FnOnce(&[ToolTableExportRow<'_>]) -> T) -> Result<T, String> {
    let assigned = tool_numbers::numbers(world)?;
    if assigned.is_empty() {
        return Err("the document has no tools to export".into());
    }
    struct OwnedRow {
        number: u32,
        name: String,
        tool: Tool,
        gauge: RowGauge,
    }
    let mut items: Vec<OwnedRow> = Vec::with_capacity(assigned.len());
    for (name, number) in assigned {
        let Some(entity) = model::find_by_name(world, &name) else { continue };
        let Some(tool) = model::tool_of(world, &entity) else { continue };
        let (tool, gauge) = match tool_body::body_of(world, &entity) {
            Some(b) => {
                let (judged, _) = tool_body::judged(world, &entity, tool)
                    .map_err(|e| format!("tool '{name}': {e}"))?;
                (judged, tool_table_gauge::row_gauge(&b))
            }
            None => (tool, RowGauge::Stored),
        };
        items.push(OwnedRow { number, name, tool, gauge });
    }
    items.sort_by_key(|r| (r.number, r.name.clone()));
    let rows: Vec<ToolTableExportRow<'_>> = items
        .iter()
        .map(|r| ToolTableExportRow {
            number: r.number,
            name: &r.name,
            tool: &r.tool,
            gauge: r.gauge,
        })
        .collect();
    Ok(write(&rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::new_world;

    #[test]
    fn export_and_import_share_one_unit_rule() {
        use ToolTableFormat::{CamTools, Hurco, PathPilot};
        assert_eq!(export_unit(CamTools, None, Unit::Inches), Unit::Millimeters);
        assert_eq!(export_unit(PathPilot, None, Unit::Inches), Unit::Inches);
        assert_eq!(export_unit(Hurco, None, Unit::Millimeters), Unit::Millimeters);
        assert_eq!(export_unit(PathPilot, Some(Unit::Millimeters), Unit::Inches), Unit::Millimeters);

        // An inch document still writes its own library format in mm, and
        // reads it back without naming a unit; an explicit inch is refused.
        let w = new_world();
        crate::units::set(&w, Unit::Inches);
        let (name, tool) = crate::tools::catalog().into_iter().next().expect("a catalog tool");
        let mut h = crate::commands::History::default();
        h.execute(&w, crate::commands::AddTool::new(&w, name, tool).expect("tool"));
        let path = Path::new("tools.camtools");
        let TableExport { format, text, .. } = export_for_path(&w, path, None, None).expect("camtools export");
        assert_eq!(format, CamTools);
        assert!(export_for_path(&w, path, None, Some(Unit::Inches)).is_err());
        let TableImport { format, .. } = parse_import_for(&w, &text, path, None, None).expect("camtools import");
        assert_eq!(format, CamTools);
        assert!(parse_import_for(&w, &text, path, None, Some(Unit::Inches)).is_err());
    }
}
