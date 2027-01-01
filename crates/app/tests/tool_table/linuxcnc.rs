//! LinuxCNC `.tbl` tool tables over MCP and a script: an export edits the
//! table of the control in place, keeps its measured lengths, and names
//! each tool to measure; a refused export leaves the file as it was.
//! Provenance: our own tests over the public LinuxCNC tool table format.

use super::{Client, tmp_dir};
use serde_json::json;

const TABLE: &str = "\
T3   P1   D+6.350000 Z+23.716000 ; old quarter inch
T99  P5   D+2.000000 Z+45.042200 ; touch probe
";

#[test]
fn an_export_over_the_controls_table_keeps_its_lengths_and_names_what_to_measure() {
    let dir = tmp_dir("lcnc");
    let src = dir.join("in.tbl");
    let table = dir.join("tool.tbl");
    std::fs::write(&src, "T3 P0 D6.35 ; 3 FLUTE 1/4\" FLAT\nT20 P0 D8 ; 8mm endmill\n").expect("write");
    std::fs::write(&table, TABLE).expect("write");
    let mut c = Client::new();
    let got = c.ok("import_tool_library", json!({ "path": src.display().to_string() }));
    assert_eq!(got["format"], json!("linuxcnc"));
    let out = c.ok("export_tool_library", json!({ "path": table.display().to_string() }));
    assert_eq!((&out["format"], &out["tools"]), (&json!("linuxcnc"), &json!(2)));
    let notes = out["notes"].as_array().expect("notes");
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(
        std::fs::read_to_string(&table).expect("read"),
        "T3   P1   D+6.350000 Z+23.716000 ; 3 FLUTE 1/4\" FLAT\n\
         T99  P5   D+2.000000 Z+45.042200 ; touch probe\n\
         T20  P20  D+8.000000 ; 8mm endmill\n"
    );
    // A second export changes nothing and has nothing to say.
    let before = std::fs::read(&table).expect("read");
    let again = c.ok("export_tool_library", json!({ "path": table.display().to_string() }));
    assert!(again.get("notes").is_none(), "{again}");
    assert_eq!(std::fs::read(&table).expect("read"), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refused_export_leaves_the_file_alone() {
    let dir = tmp_dir("lcnc-refused");
    let src = dir.join("in.tbl");
    std::fs::write(&src, "T3 P0 D6.35 ; quarter\n").expect("write");
    let mut c = Client::new();
    c.ok("import_tool_library", json!({ "path": src.display().to_string() }));
    for (text, units) in [("not a table\n", "mm"), ("; only notes\n", "mm"), (TABLE, "inch")] {
        let path = dir.join("tool.tbl");
        std::fs::write(&path, text).expect("write");
        let err = c.refused("export_tool_library", json!({ "path": path.display().to_string(), "units": units }));
        assert!(err.contains("tool.tbl"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), text);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `.camtools` library (what a converter writes) goes out to the table
/// with its own tool numbers, and no cutter type is lost on the way in.
#[test]
fn a_library_goes_from_camtools_to_the_control_with_its_numbers() {
    let dir = tmp_dir("lcnc-chain");
    let (lib, table) = (dir.join("shop.camtools"), dir.join("tool.tbl"));
    let def = |kind: &str, d: f64, tip: f64| {
        json!({ "kind": kind, "diameter": d, "corner_r": 0.0, "tip_angle": tip, "flute_len": 12.0, "shank_d": 6.0,
                "shank_len": 20.0, "holder_d": 28.0, "holder_len": 30.0, "material_group": "aluminum", "rpm": 16000.0, "feed": 800.0 })
    };
    let doc = json!({ "format": "camcraft-tools", "version": 10, "units": "mm", "tools": [
        { "name": "3.1MM DRILL", "number": 2, "definition": def("drill", 3.1, 118.0) },
        { "name": "6mm spot drill", "number": 9, "definition": def("spot_drill", 6.0, 90.0) },
    ] });
    std::fs::write(&lib, doc.to_string()).expect("write");
    std::fs::write(&table, "T9 P2 D+6.000000 Z+17.474392 ; 6mm spot drill\n").expect("write");
    let out = camcraft_app::script::run(&format!(
        "cam.importTools({:?}); cam.exportTools({:?})",
        lib.display().to_string(),
        table.display().to_string()
    ));
    assert!(out.ok, "{:?}", out.errors);
    assert_eq!(out.result["notes"].as_array().map(Vec::len), Some(1), "{}", out.result);
    assert_eq!(
        std::fs::read_to_string(&table).expect("read"),
        "T9 P2 D+6.000000 Z+17.474392 ; 6mm spot drill\nT2   P1   D+3.100000 ; 3.1MM DRILL\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The table in a configuration folder can be a link to the real file: the
/// export writes the real file, keeps the link and leaves no other file.
#[cfg(unix)]
#[test]
fn an_export_writes_through_a_link_and_leaves_no_other_file() {
    let dir = tmp_dir("lcnc-link");
    let (src, real, link) = (dir.join("in.tbl"), dir.join("real.tbl"), dir.join("tool.tbl"));
    std::fs::write(&src, "T3 P0 D6.35 ; quarter\n").expect("write");
    std::fs::write(&real, TABLE.trim_end()).expect("write");
    std::os::unix::fs::symlink(&real, &link).expect("link");
    let mut c = Client::new();
    c.ok("import_tool_library", json!({ "path": src.display().to_string() }));
    c.ok("export_tool_library", json!({ "path": link.display().to_string() }));
    assert!(std::fs::symlink_metadata(&link).expect("link").file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(&real).expect("read"), TABLE.trim_end().replace("old quarter inch", "quarter"));
    assert_eq!(std::fs::read_dir(&dir).expect("folder").count(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A named line with no diameter does not stop the other tools: it is named
/// in the reply and the summary. Its line stays at the next export. A replace
/// refuses, because it would remove that tool from the document.
#[test]
fn an_import_names_the_tools_without_a_diameter_and_takes_the_others() {
    let dir = tmp_dir("lcnc-left-out");
    let table = dir.join("tool.tbl");
    let text = "T3   P1   D+6.350000 Z+23.716000 ; em\nT17  P0   Z+12.428005 ; 3mm thread mill\nT101 P0   ; New Tool\n";
    std::fs::write(&table, text).expect("write");
    let path = table.display().to_string();
    let mut c = Client::new();
    let err = c.refused("import_tool_library", json!({ "path": path, "mode": "replace" }));
    assert!(err.contains("T17") && err.contains("T101"), "{err}");
    let got = c.ok("import_tool_library", json!({ "path": path }));
    assert_eq!(got["added"], json!(["em"]));
    assert_eq!(got["left_out"], json!(["T17 '3mm thread mill'", "T101 'New Tool'"]));
    let summary = got["summary"].as_str().expect("summary");
    assert!(summary.contains("2 NOT imported") && summary.contains("T17"), "{summary}");
    c.ok("export_tool_library", json!({ "path": path }));
    assert_eq!(std::fs::read_to_string(&table).expect("read"), text);
    let _ = std::fs::remove_dir_all(&dir);
}
