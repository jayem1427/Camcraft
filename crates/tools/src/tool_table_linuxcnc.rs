//! LinuxCNC tool table (`.tbl`) reader and writer: one `T P X..W D I J Q
//! ;comment` line for each tool, in machine units.
//! Provenance: our own code from the public LinuxCNC documentation, "Tool
//! Compensation", section "Tool Table Format" (docs/src/gcode/
//! tool-compensation.adoc, 2.9); no LinuxCNC source consulted.
//!
//! The control owns the file: it stores the measured lengths (`Z`), the
//! pockets and the other offsets there. So the writer edits an existing
//! table in place. It writes only the diameter (`D`) and the comment of a
//! tool that the document has, adds a line for a tool that the table lacks,
//! and leaves each other word and line as it is.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use camcraft_geometry::geometry::units::{MM_PER_INCH, Unit};

use crate::tool_table::{ToolTableEntry, ToolTableExportRow, from_mm, to_mm};
use crate::tool_table_pathpilot_desc::tool_from_description;
use crate::tools::{Tool, ToolKind};

/// The words a line can have, by the public table.
const WORDS: &str = "TPXYZABCUVWDIJQ";
/// The highest pocket number the public table states.
const MAX_POCKET: u32 = 1000;
/// LinuxCNC cuts a long comment when it writes the file. A comment of at
/// least this many characters that starts the tool's name is that name.
const CUT_COMMENT_MIN: usize = 30;
/// Two diameters this near in mm are one diameter, and the table keeps its
/// text: a library in inches gives 3.099999 for a 3.1 mm drill. An edit in
/// the third decimal of a millimetre is still a change.
const SAME_D_MM: f64 = 6e-4;
/// Two diameters within 0.5 % are one cutter: a table can be typed with few
/// decimals (0.236 in for 6 mm).
const SAME_TOOL: f64 = 0.005;
/// Typical diameters this many times apart are in two length units.
const OTHER_UNIT: f64 = 8.0;

/// A written table and what the operator must know about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableMerge {
    pub text: String,
    /// One line for each tool whose length the control must measure.
    pub notes: Vec<String>,
}

/// A table that was read: its tools, and the named lines that state no
/// diameter, each as `T17 'name'`. The caller must show those.
#[derive(Clone, Debug, PartialEq)]
pub struct TableRead {
    pub entries: Vec<ToolTableEntry>,
    pub left_out: Vec<String>,
}

/// One line of the file: its words, and the comment after the first `;`.
struct Line<'a> {
    words: Vec<(char, f64)>,
    comment: &'a str,
}

impl Line<'_> {
    fn get(&self, letter: char) -> Option<f64> {
        self.words.iter().find(|(l, _)| *l == letter).map(|(_, v)| *v)
    }

    /// A word that holds a whole number of 0 or more.
    fn whole(&self, letter: char) -> Option<u32> {
        let v = self.get(letter)?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = (v >= 0.0 && v <= f64::from(u32::MAX) && v.fract() == 0.0).then_some(v as u32);
        n
    }
}

/// Read one line. `None` for an empty line or a line with only a comment.
fn read_line(raw: &str, no: usize) -> Result<Option<Line<'_>>, String> {
    let (body, comment) = raw.split_once(';').unwrap_or((raw, ""));
    if body.trim().is_empty() {
        return Ok(None);
    }
    let bad = |why: String| format!("not a LinuxCNC tool table: line {no}: {why}");
    let mut words: Vec<(char, f64)> = Vec::new();
    for token in body.split_whitespace() {
        let mut chars = token.chars();
        let letter = chars.next().map_or(' ', |c| c.to_ascii_uppercase());
        if !WORDS.contains(letter) {
            return Err(bad(format!("'{token}' is not a tool table word")));
        }
        let value: f64 = chars
            .as_str()
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite())
            .ok_or_else(|| bad(format!("'{token}' has no number")))?;
        if words.iter().any(|(l, _)| *l == letter) {
            return Err(bad(format!("the word {letter} appears twice")));
        }
        words.push((letter, value));
    }
    let line = Line { words, comment: comment.trim() };
    if line.whole('T').is_none() {
        return Err(bad("no tool number (T)".into()));
    }
    Ok(Some(line))
}

/// Whether the first line that holds data reads as a tool table line.
#[must_use]
pub(crate) fn looks_like(text: &str) -> bool {
    text.lines()
        .enumerate()
        .find_map(|(i, raw)| read_line(raw, i).transpose())
        .is_some_and(|l| l.is_ok())
}

/// Every tool of the table, or a refusal that names each line without a
/// diameter.
pub(crate) fn parse(text: &str, unit: Unit) -> Result<Vec<ToolTableEntry>, String> {
    let table = read(text, unit)?;
    if table.left_out.is_empty() { Ok(table.entries) } else { Err(no_diameter(&table.left_out)) }
}

/// The refusal for the lines `left_out`.
#[must_use]
pub fn no_diameter(left_out: &[String]) -> String {
    format!(
        "the LinuxCNC tool table has no diameter (D) for {} - give each one its diameter, or remove its line",
        left_out.join(", ")
    )
}

/// Read the tools that the table states whole. A line with a name and no
/// diameter is left out by name; each other fault refuses the table.
pub fn read(text: &str, unit: Unit) -> Result<TableRead, String> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut seen: HashSet<u32> = HashSet::new();
    let mut entries: Vec<ToolTableEntry> = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let no = i.saturating_add(1);
        let Some(line) = read_line(raw, no)? else { continue };
        let Some(number) = line.whole('T').filter(|n| *n > 0) else { continue }; // T0 is "no tool"
        if !seen.insert(number) {
            return Err(format!("LinuxCNC tool table line {no}: tool number T{number} appears twice"));
        }
        let name = if line.comment.is_empty() { format!("Tool T{number}") } else { line.comment.to_owned() };
        if ['I', 'J', 'Q'].iter().any(|l| line.get(*l).is_some_and(|v| v != 0.0)) {
            return Err(format!(
                "LinuxCNC tool table line {no} tool T{number} '{name}': a lathe tool (I, J or Q) cannot be imported from a tool table"
            ));
        }
        let d = line.get('D').unwrap_or(0.0);
        if d < 0.0 {
            return Err(format!("LinuxCNC tool table line {no} tool T{number} '{name}': negative diameter {d}"));
        }
        if d == 0.0 {
            if !line.comment.is_empty() {
                left_out.push(format!("T{number} '{name}'"));
            }
            continue;
        }
        let tool = tool_from_comment(&name, to_mm(d, unit), unit, no)?;
        // #7153: the table has no pitch, so a thread mill lands with its
        // pitch not set; the operation that uses it asks for the pitch.
        if let Some(why) = tool.why_not_sane_with_the_pitch_unknown() {
            return Err(format!("LinuxCNC tool table line {no} tool T{number} '{name}': {why}"));
        }
        entries.push(ToolTableEntry { number, name, tool });
    }
    if entries.is_empty() {
        return Err(if left_out.is_empty() { "the LinuxCNC tool table holds no tools".into() } else { no_diameter(&left_out) });
    }
    crate::tool_table::disambiguate_names(&mut entries);
    Ok(TableRead { entries, left_out })
}

/// The table states no cutter type: the comment is read as a PathPilot
/// description is, and a spot drill by its own name.
fn tool_from_comment(name: &str, diameter_mm: f64, unit: Unit, no: usize) -> Result<Tool, String> {
    let mut tool = tool_from_description("LinuxCNC tool table line", name, diameter_mm, 0.0, unit, no)?;
    let lower = name.to_ascii_lowercase();
    if tool.kind == ToolKind::Drill && (lower.contains("spot drill") || lower.contains("spotting")) {
        tool.kind = ToolKind::SpotDrill;
        tool.tip_angle = 90.0;
    }
    Ok(tool)
}

/// Write `rows` over the table `existing` (`None`, or a blank file: a new
/// table). `unit_stated`: the caller named `unit`, so a table whose unit no
/// shared tool shows is not judged by the size of its diameters.
pub fn merge(
    existing: Option<&str>,
    rows: &[ToolTableExportRow<'_>],
    unit: Unit,
    unit_stated: bool,
) -> Result<TableMerge, String> {
    if rows.is_empty() {
        return Err("the document has no tools to export".into());
    }
    let mut wanted: BTreeMap<u32, (&str, f64)> = BTreeMap::new();
    for row in rows {
        if !turns_in_a_mill(row.tool.kind) {
            return Err(format!(
                "tool '{}': {} cannot be exported to a LinuxCNC mill tool table",
                row.name, row.tool.kind
            ));
        }
        if let Some((other, _)) = wanted.insert(row.number, (row.name, from_mm(row.tool.diameter, unit))) {
            return Err(format!(
                "tools '{other}' and '{}' are both T{} - give one of them its own tool number",
                row.name, row.number
            ));
        }
    }

    let old = existing.unwrap_or_default();
    let (bom, old) = old.strip_prefix('\u{FEFF}').map_or(("", old), |rest| ("\u{FEFF}", rest));
    // Each line keeps its own end; a new line takes the end of the first one.
    let eol = if old.split_inclusive('\n').next().is_some_and(|l| l.ends_with("\r\n")) { "\r\n" } else { "\n" };
    let unchecked = check_unit(old, &wanted, unit, unit_stated)?;
    let mut out = String::with_capacity(old.len());
    out.push_str(bom);
    let mut notes: Vec<String> = unchecked.into_iter().collect();
    let mut seen: HashSet<u32> = HashSet::new();
    let mut pockets: BTreeSet<u32> = BTreeSet::new();
    for (i, whole) in old.split_inclusive('\n').enumerate() {
        let no = i.saturating_add(1);
        let (raw, end) = split_end(whole);
        let Some(line) = read_line(raw, no)? else {
            out.push_str(whole);
            continue;
        };
        pockets.extend(line.whole('P'));
        let Some(number) = line.whole('T') else { continue }; // read_line refused it
        if !seen.insert(number) {
            return Err(format!("LinuxCNC tool table line {no}: tool number T{number} appears twice"));
        }
        let Some((name, d)) = wanted.remove(&number) else {
            out.push_str(whole);
            continue;
        };
        let old_d = line.get('D').filter(|v| *v > 0.0);
        let same_d = old_d.is_some_and(|o| (to_mm(o, unit) - to_mm(d, unit)).abs() <= SAME_D_MM);
        let same_name = names_the_same(line.comment, name);
        out.push_str(&edited(raw, (!same_d).then_some(d), (!same_name).then_some(name)));
        out.push_str(end);
        let mut changes: Vec<String> = Vec::new();
        if !same_name && !line.comment.is_empty() {
            changes.push(format!("was '{}'", line.comment));
        }
        if let Some(o) = old_d.filter(|_| !same_d) {
            changes.push(format!("diameter {o} -> {d:.6}"));
        }
        if !changes.is_empty() {
            let z = if line.get('Z').is_some_and(|z| z != 0.0) { "its stored length is kept" } else { "it has no length" };
            notes.push(format!("T{number} '{name}' changed ({}): {z} - measure it on the control", changes.join(", ")));
        }
    }
    if !seen.is_empty() && !wanted.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    for (number, (name, d)) in wanted {
        let pocket = free_pocket(number, &pockets)
            .ok_or_else(|| format!("tool '{name}': no pocket of 1-{MAX_POCKET} is free in the LinuxCNC tool table"))?;
        pockets.insert(pocket);
        out.push_str(&format!("T{number:<3} P{pocket:<3} D{d:+.6} ; {name}{eol}"));
        notes.push(format!("T{number} '{name}' is new (pocket {pocket}) and has no length - measure it on the control"));
    }
    Ok(TableMerge { text: out, notes })
}

/// A line and its end (`\n`, `\r\n`, or none at the end of the file).
fn split_end(whole: &str) -> (&str, &str) {
    let line = whole.strip_suffix('\n').map_or(whole, |l| l.strip_suffix('\r').unwrap_or(l));
    whole.split_at(line.len())
}

/// Judge that the table `old` is a tool table in `unit`. The file states no
/// unit, so the tools that both sides have tell it: one that agrees proves
/// the unit, and else one that is 25.4 times off refuses. With no such tool
/// the typical diameters are compared, unless the caller stated the unit.
/// Gives the note to show when nothing could prove the unit.
fn check_unit(
    old: &str,
    wanted: &BTreeMap<u32, (&str, f64)>,
    unit: Unit,
    unit_stated: bool,
) -> Result<Option<String>, String> {
    let mut lines = 0_usize;
    let mut table: Vec<f64> = Vec::new();
    let (mut agrees, mut other): (bool, Option<String>) = (false, None);
    for (i, whole) in old.split_inclusive('\n').enumerate() {
        let Some(line) = read_line(split_end(whole).0, i.saturating_add(1))? else { continue };
        lines = lines.saturating_add(1);
        let Some(o) = line.get('D').filter(|v| *v > 0.0) else { continue };
        table.push(o);
        let Some((number, (name, d))) = line.whole('T').and_then(|n| wanted.get_key_value(&n)) else { continue };
        let near = |a: f64, b: f64| (a - b).abs() <= SAME_TOOL * b;
        agrees |= near(o, *d);
        if near(o * MM_PER_INCH, *d) || near(o, *d * MM_PER_INCH) {
            other.get_or_insert_with(|| format!("T{number} '{name}' has diameter {o} there and {d:.6} in the export"));
        }
    }
    if lines == 0 {
        return if old.trim().is_empty() {
            Ok(None)
        } else {
            Err("not a LinuxCNC tool table: it has comments and no tool - choose another file, or delete this one".into())
        };
    }
    if agrees || table.is_empty() {
        return Ok(None);
    }
    let word = match unit {
        Unit::Millimeters => "mm",
        Unit::Inches => "inches",
    };
    if let Some(why) = other {
        return Err(format!("the table is in the other length unit: {why} - export in the machine's unit, not {word}"));
    }
    if unit_stated {
        return Ok(None);
    }
    let (o, d) = (middle(table), middle(wanted.values().map(|(_, d)| *d).collect()));
    if o * OTHER_UNIT < d || d * OTHER_UNIT < o {
        return Err(format!(
            "the table looks like it is in the other length unit: its typical diameter is {o} and the export's is {d:.6} {word} - \
             export in the machine's unit, or state the unit in a script or MCP call"
        ));
    }
    Ok(Some(format!("no tool in the table shows its length unit: the diameters are written in {word}, check that the machine uses it")))
}

/// The middle value of a list that is not empty.
fn middle(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// The tool's own number when that pocket is free, else the lowest free one.
fn free_pocket(number: u32, taken: &BTreeSet<u32>) -> Option<u32> {
    std::iter::once(number)
        .chain(1..=MAX_POCKET)
        .find(|p| (1..=MAX_POCKET).contains(p) && !taken.contains(p))
}

fn names_the_same(comment: &str, name: &str) -> bool {
    comment == name.trim() || (comment.chars().count() >= CUT_COMMENT_MIN && name.trim().starts_with(comment))
}

/// `raw` with a new `D` word and a new comment; each other word keeps its
/// text and its place.
fn edited(raw: &str, d: Option<f64>, name: Option<&str>) -> String {
    let (body, comment) = raw.split_once(';').map_or((raw, None), |(b, c)| (b, Some(c)));
    let mut body = body.to_owned();
    if let Some(d) = d {
        let word = format!("D{d:+.6}");
        let at = body.char_indices().find(|(_, c)| c.eq_ignore_ascii_case(&'D')).map(|(i, _)| i);
        if let Some(start) = at {
            let len = body[start..].find(char::is_whitespace).unwrap_or(body.len() - start);
            body.replace_range(start..start + len, &word);
        } else {
            body = format!("{} {word} ", body.trim_end());
        }
    }
    match (name, comment) {
        (Some(n), _) => format!("{} ; {n}", body.trim_end()),
        (None, Some(c)) => format!("{body};{c}"),
        (None, None) => body,
    }
}

/// The kinds a milling spindle turns (or carries: a probe).
fn turns_in_a_mill(kind: ToolKind) -> bool {
    !matches!(
        kind,
        ToolKind::Turning
            | ToolKind::Groove
            | ToolKind::Thread
            | ToolKind::Form
            | ToolKind::Torch
            | ToolKind::Waterjet
            | ToolKind::Laser
            | ToolKind::Electrode
            | ToolKind::Wire
    )
}
