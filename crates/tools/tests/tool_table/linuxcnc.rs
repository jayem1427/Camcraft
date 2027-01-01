//! LinuxCNC `.tbl` tool tables: the reader, and the writer that edits the
//! table of the control in place.
//! Provenance: our own tests over the public LinuxCNC tool table format.

use camcraft_geometry::geometry::units::Unit;
use camcraft_tools::tool_table::{RowGauge, ToolTableExportRow, ToolTableFormat, detect_format, parse_controller_table};
use camcraft_tools::tool_table_linuxcnc::{self, TableMerge, merge};
use camcraft_tools::tools::{Tool, ToolKind, catalog};
use std::path::Path;

/// As LinuxCNC writes a table: measured lengths, a shared pocket 0, a
/// comment cut short, rows with no length and rows with no diameter.
const TABLE: &str = "\
T2   P0   D+3.100000 Z+17.742489 ; 3.1MM DRILL BIT
T3   P1   D+6.350000 Z+23.716000 ; 3 FLUTE 1/4\" FLAT END MILL
T7   P0   D+6.000000 ; 1 FLUTE 6mm
T16  P0   D+4.760000 Z+35.940944 ; M6x1.0 SINGLE TOOTH THREAD MILL 4FL 4.
T17  P0   Z+12.428005 ; 3mm thread mill
T99  P5   D+2.000000 Z+45.042200 ; touch probe
";

fn mill(d: f64) -> Tool {
    let mut t = catalog().into_iter().find(|(_, t)| t.kind == ToolKind::EndMill).expect("an end mill").1;
    t.diameter = d;
    t
}

fn export(table: Option<&str>, tools: &[(u32, &str, f64)], unit: Unit) -> Result<TableMerge, String> {
    let tools: Vec<(u32, &str, Tool)> = tools.iter().map(|(n, name, d)| (*n, *name, mill(*d))).collect();
    let rows: Vec<ToolTableExportRow<'_>> = tools
        .iter()
        .map(|(number, name, tool)| ToolTableExportRow { number: *number, name, tool, gauge: RowGauge::Stored })
        .collect();
    merge(table, &rows, unit, false)
}

fn read(text: &str) -> Result<Vec<camcraft_tools::tool_table::ToolTableEntry>, String> {
    parse_controller_table(ToolTableFormat::LinuxCnc, text, Unit::Millimeters)
}

#[test]
fn the_format_is_found_by_its_extension_its_name_and_its_content() {
    assert_eq!(detect_format(Path::new("tool.tbl"), None), Some(ToolTableFormat::LinuxCnc));
    assert_eq!(detect_format(Path::new("x.txt"), Some(TABLE)), Some(ToolTableFormat::LinuxCnc));
    assert_eq!(detect_format(Path::new("x.txt"), Some("G0 X0 Y0")), None);
    assert_eq!(ToolTableFormat::parse_opt("LinuxCNC"), Ok(Some(ToolTableFormat::LinuxCnc)));
}

#[test]
fn a_table_with_the_same_tools_comes_back_byte_for_byte() {
    let same = [
        (2, "3.1MM DRILL BIT", 3.1),
        (3, "3 FLUTE 1/4\" FLAT END MILL", 6.35),
        (16, "M6x1.0 SINGLE TOOTH THREAD MILL 4FL 4.76 NECK 3.33 x 19", 4.76),
    ];
    let out = export(Some(TABLE), &same, Unit::Millimeters).expect("merge");
    assert_eq!(out.text, TABLE);
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    let crlf = TABLE.replace('\n', "\r\n");
    assert_eq!(export(Some(&crlf), &same, Unit::Millimeters).expect("crlf").text, crlf);
}

#[test]
fn a_changed_tool_keeps_its_length_and_pocket_and_is_named() {
    let out = export(Some(TABLE), &[(3, "4 FLUTE 6mm FLAT", 6.0), (7, "1 FLUTE 6mm", 6.0), (17, "3mm thread mill", 3.0)], Unit::Millimeters).expect("merge");
    assert!(out.text.contains("T3   P1   D+6.000000 Z+23.716000 ; 4 FLUTE 6mm FLAT\n"), "{}", out.text);
    assert!(out.text.contains("T17  P0   Z+12.428005 D+3.000000 ; 3mm thread mill\n"), "{}", out.text);
    // A diameter the table lacked is no change of the cutter: one note only.
    assert_eq!(out.notes.len(), 1, "{:?}", out.notes);
    assert!(out.notes[0].contains("T3") && out.notes[0].contains("measure"), "{:?}", out.notes);
    for kept in TABLE.lines().filter(|l| !l.starts_with("T3 ") && !l.starts_with("T17")) {
        assert!(out.text.lines().any(|l| l == kept), "{kept} is not in {}", out.text);
    }
}

#[test]
fn a_new_tool_gets_a_free_pocket_no_length_and_a_note() {
    let out = export(Some(TABLE), &[(5, "5mm endmill", 5.0), (7, "1 FLUTE 6mm", 6.0), (20, "8mm endmill", 8.0)], Unit::Millimeters).expect("merge");
    assert!(out.text.starts_with(TABLE), "the old lines stay");
    // Pocket 5 is the probe's, and 1 is taken: T5 gets the lowest free one.
    assert!(out.text.contains("T5   P2   D+5.000000 ; 5mm endmill\n"), "{}", out.text);
    assert!(out.text.contains("T20  P20  D+8.000000 ; 8mm endmill\n"), "{}", out.text);
    assert!(!out.text.lines().last().expect("a line").contains('Z'), "no made-up length");
    assert_eq!(out.notes.len(), 2);
    let fresh = export(None, &[(2, "a", 3.0)], Unit::Inches).expect("new table");
    assert_eq!(fresh.text, "T2   P2   D+0.118110 ; a\n");
}

#[test]
fn a_file_that_is_no_table_or_is_in_the_other_unit_is_refused() {
    for bad in ["hello world\n", "T1 P1 D6 D7 ; twice\n", "T1 P1 Zfoo ; x\n", "P1 D6 ; no tool\n", "T1 P1\nT1 P2\n", "T1 P1 D1e999\n"] {
        assert!(export(Some(bad), &[(1, "a", 6.0)], Unit::Millimeters).is_err(), "{bad}");
    }
    let err = export(Some(TABLE), &[(3, "3 FLUTE 1/4\" FLAT END MILL", 6.35)], Unit::Inches).unwrap_err();
    assert!(err.contains("unit") && err.contains("T3"), "{err}");
    assert!(export(None, &[(1, "a", 6.0), (1, "b", 6.0)], Unit::Millimeters).unwrap_err().contains("both T1"));
    let insert = catalog().into_iter().find(|(_, t)| t.kind == ToolKind::Turning).expect("an insert").1;
    let row = ToolTableExportRow { number: 1, name: "turn", tool: &insert, gauge: RowGauge::Stored };
    assert!(merge(None, &[row], Unit::Millimeters, false).unwrap_err().contains("turn"));
}

#[test]
fn the_reader_takes_numbers_diameters_and_kinds_and_never_the_length() {
    let text = "; my tools\n\nT0 P0 ; empty\nT2 P0 D3.1 Z17.7 ; 3.1MM DRILL BIT\nt3 p1 d+6.35 z+23.7 ; 3 FLUTE 1/4\" FLAT\n\
                T4 P0 D3 ; 3mm ball end mill\nT9 P2 D6 ; 6mm spot drill\nT16 P0 D4.76 ; SINGLE TOOTH THREAD MILL 4FL\nT99 P5 D2 ; touch probe\nT100 P0\n";
    let tools = read(text).expect("reads");
    let kinds: Vec<(u32, ToolKind)> = tools.iter().map(|e| (e.number, e.tool.kind)).collect();
    assert_eq!(
        kinds,
        [
            (2, ToolKind::Drill),
            (3, ToolKind::EndMill),
            (4, ToolKind::BallNose),
            (9, ToolKind::SpotDrill),
            (16, ToolKind::ThreadMillSingle),
            (99, ToolKind::Probe),
        ]
    );
    assert_eq!(tools[1].name, "3 FLUTE 1/4\" FLAT");
    assert_eq!((tools[1].tool.flutes, tools[4].tool.flutes), (Some(3), Some(4)));
    assert!((tools[1].tool.flute_len - 23.7).abs() > 1.0, "the length offset is no flute length");
    let inch = parse_controller_table(ToolTableFormat::LinuxCnc, "T1 P1 D0.25 ; em", Unit::Inches).expect("inch");
    assert!((inch[0].tool.diameter - 6.35).abs() < 1e-9);
}

#[test]
fn the_reader_names_every_row_it_cannot_take() {
    let err = read("T17 P0 Z12 ; 3mm thread mill\nT3 P1 D6 ; em\nT101 P0 ; New Tool\n").unwrap_err();
    assert!(err.contains("T17") && err.contains("T101") && !err.contains("T3 "), "{err}");
    let err = read("T1 P1 D1 I10 J20 Q2 ; insert\n").unwrap_err();
    assert!(err.contains("lathe"), "{err}");
    assert!(read("T1 P1 D6 ; a\nT1 P2 D6 ; b\n").unwrap_err().contains("twice"));
    assert!(read("T1 P1 D-6 ; a\n").unwrap_err().contains("negative"));
    assert!(read("; nothing\n").unwrap_err().contains("no tools"));
}

/// An export that changes nothing gives the same bytes, whatever the line
/// ends, the end of the file and the byte order mark are.
#[test]
fn line_ends_the_last_line_and_the_byte_order_mark_stay() {
    let same = [(2, "3.1MM DRILL BIT", 3.1)];
    let cut = TABLE.trim_end();
    let mixed = TABLE.replacen('\n', "\r\n", 2);
    for table in [cut.to_owned(), cut.replace('\n', "\r\n"), mixed, format!("\u{FEFF}{TABLE}"), format!("; mine\n\n{TABLE}\n\n")] {
        assert_eq!(export(Some(&table), &same, Unit::Millimeters).expect("merge").text, table);
    }
    // A new tool after a last line with no end starts its own line.
    let more = [(2, "3.1MM DRILL BIT", 3.1), (20, "8mm", 8.0)];
    let out = export(Some(cut), &more, Unit::Millimeters).expect("merge").text;
    assert_eq!(out, format!("{cut}\nT20  P20  D+8.000000 ; 8mm\n"));
    let out = export(Some(&cut.replace('\n', "\r\n")), &more, Unit::Millimeters).expect("merge").text;
    assert!(out.ends_with("touch probe\r\nT20  P20  D+8.000000 ; 8mm\r\n"), "{out:?}");
    // A changed last line stays without an end.
    let out = export(Some("T1 P1 D6 Z9 ; a"), &[(1, "b", 6.0)], Unit::Millimeters).expect("merge").text;
    assert_eq!(out, "T1 P1 D6 Z9 ; b");
}

#[test]
fn a_file_with_only_comments_is_no_table_and_a_blank_one_is_new() {
    let err = export(Some("; notes\n; of mine\n"), &[(1, "a", 6.0)], Unit::Millimeters).unwrap_err();
    assert!(err.contains("not a LinuxCNC tool table"), "{err}");
    for blank in ["", "\n", " \r\n"] {
        let text = export(Some(blank), &[(1, "a", 6.0)], Unit::Millimeters).expect("new").text;
        assert_eq!(text.trim(), "T1   P1   D+6.000000 ; a");
    }
    assert_eq!(detect_format(Path::new("x.txt"), Some("; only a comment\n")), None);
}

#[test]
fn a_table_in_the_other_unit_is_refused_also_when_it_is_rounded_or_shares_no_tool() {
    let mm = Unit::Millimeters;
    // 6 mm typed as 0.236 in: 25.42 times, not 25.4.
    let err = export(Some("T1 P1 D0.236 Z1.5 ; a\n"), &[(1, "a", 6.0)], mm).unwrap_err();
    assert!(err.contains("other length unit") && err.contains("T1"), "{err}");
    // No tool in common, and a shared number with another cutter.
    let inch = "T1 P1 D0.25 Z1 ; a\nT2 P2 D0.5 Z1 ; b\nT3 P3 D0.125 Z1 ; c\n";
    assert!(export(Some(inch), &[(9, "x", 6.0)], mm).unwrap_err().contains("other length unit"));
    assert!(export(Some(inch), &[(1, "x", 10.0)], mm).unwrap_err().contains("other length unit"));
    assert!(export(Some(TABLE), &[(50, "x", 6.0)], Unit::Inches).unwrap_err().contains("other length unit"));
}

#[test]
fn a_tool_that_agrees_proves_the_unit_and_an_unproved_one_is_noted() {
    let mm = Unit::Millimeters;
    // T2 goes from 1 mm to 25.4 mm: T1 proves the unit, so it is a new cutter.
    let out = export(Some("T1 P1 D6 Z9 ; a\nT2 P2 D1 Z9 ; b\n"), &[(1, "a", 6.0), (2, "c", 25.4)], mm).expect("merge");
    assert!(out.text.contains("T2 P2 D+25.400000 Z9 ; c") && out.notes.len() == 1, "{out:?}");
    // Nothing in common, sizes alike: written, and the note asks for a check.
    let out = export(Some("T1 P1 D6 Z9 ; a\n"), &[(2, "b", 8.0)], mm).expect("merge");
    assert!(out.notes[0].contains("length unit") && out.notes[0].contains("mm"), "{:?}", out.notes);
    // A stated unit settles a table that only looks odd, never one that a tool proves wrong.
    let big = mill(50.0);
    let row = |number| ToolTableExportRow { number, name: "big", tool: &big, gauge: RowGauge::Stored };
    let small = "T1 P1 D1 Z9 ; engraver\n";
    assert!(merge(Some(small), &[row(2)], mm, false).is_err());
    assert!(merge(Some(small), &[row(2)], mm, true).expect("stated").text.starts_with(small));
    assert!(merge(Some("T1 P1 D1.9685 Z9 ; big\n"), &[row(1)], mm, true).is_err());
}

/// A library in inches gives 3.099999 for a 3.1 mm drill: the table keeps its
/// own text and no tool is to measure. A real edit is still written.
#[test]
fn a_rounded_diameter_is_no_change_and_a_real_one_is() {
    let line = "T2   P0   D+3.100000 Z+17.742489 ; drill\n";
    for d in [0.122_047_2 * 25.4, 3.1 + 1e-6, 3.1 - 5e-4] {
        let out = export(Some(line), &[(2, "drill", d)], Unit::Millimeters).expect("merge");
        assert_eq!((out.text.as_str(), out.notes.len()), (line, 0), "{d}");
    }
    let out = export(Some(line), &[(2, "drill", 3.101)], Unit::Millimeters).expect("merge");
    assert!(out.text.contains("D+3.101000") && out.notes.len() == 1, "{out:?}");
    // In an inch table the limit is the same length, not the same number.
    let out = export(Some("T2 P0 D0.2500 Z1 ; em\n"), &[(2, "em", 6.35 + 0.0025)], Unit::Inches).expect("merge");
    assert!(out.text.contains("D+0.250098"), "{}", out.text);
}

#[test]
fn a_table_reads_without_the_lines_that_state_no_diameter_and_names_them() {
    let table = tool_table_linuxcnc::read(TABLE, Unit::Millimeters).expect("reads");
    assert_eq!(table.entries.iter().map(|e| e.number).collect::<Vec<_>>(), [2, 3, 7, 16, 99]);
    assert_eq!(table.left_out, ["T17 '3mm thread mill'"]);
    let err = tool_table_linuxcnc::read("T17 P0 Z12 ; a\n", Unit::Millimeters).unwrap_err();
    assert!(err.contains("T17"), "{err}");
}
