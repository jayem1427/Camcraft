//! A section whose setup holds the part turned by a rotary (the setup's
//! index angle). Provenance: our own design over the modal rotary words of
//! RS-274; the manifest-flag pattern of this repo. No vendor material.
//!
//! The moves of the section are upright and already in the turned position,
//! so arcs, canned cycles and probing stay as they are. Only the angle is
//! new: two PARAMs state it before the section opens ([`state`]). The script
//! lifts Z to its safe height, turns the rotary, and then goes across.
//!
//! A script that does not read the PARAMs would cut at the angle the last
//! section left. So a script declares `setupIndex = true`, and a stream that
//! states an angle through a script without it is refused by name
//! ([`undeclared`]).

use serde_json::{Value, json};

use super::cnc::Record;

/// The PARAM that names the rotary, as the machine file does.
pub const ROTARY: &str = "IndexRotary";
/// The PARAM that states the angle word, degrees.
pub const ANGLE: &str = "IndexAngle";

/// State the angle on one operation's records, before its section opens.
pub fn state(records: &mut Vec<Record>, rotary: &str, angle_deg: f64) {
    let at = records.iter().position(|r| matches!(r, Record::Section { begin: true })).unwrap_or(records.len());
    for (k, (name, value)) in [(ROTARY, json!(rotary)), (ANGLE, json!(angle_deg))].into_iter().enumerate() {
        records.insert(at.saturating_add(k), Record::Param { name: name.into(), value });
    }
}

/// The refusal for a script that does not declare `setupIndex`.
pub(super) fn undeclared(op: &str, value: &Value) -> String {
    let who = if op.is_empty() { String::new() } else { format!("operation {op}: ") };
    format!(
        "{who}its setup turns a rotary to {value} degrees, and this post script does not declare setupIndex (it does not read PARAM IndexAngle), so the cut would run at another angle - use a post that reads it, or hold the part turned with no rotary angle on the setup"
    )
}

#[cfg(test)]
mod tests {
    use crate::post::engine;

    const HEAD: &str = "PARAM WorkOffset G54\nPARAM ClearancePlane 50\nPARAM RetractPlane 10\nPARAM OriginX 0\nPARAM OriginY 0\nPARAM OriginZ 0\nTOOL 2 \"8MM BALL\"\nPARAM SpindleSpeed 9000\nPARAM OperationName Side\n";
    const ANGLE: &str = "PARAM IndexRotary A\nPARAM IndexAngle 90\n";
    const SECTION: &str = "SECTION Side\nRapid X 0 Y 0 Z 15000\nFeed X 0 Y 0 Z 0 F 400000\nENDSECTION\n";

    /// What is said of the stream through a script with this manifest line.
    fn said(flag: &str, angle: &str) -> String {
        let cps = format!("{flag}\nfunction onSection() {{ writeln(\"(S)\"); }}\n");
        let out = engine::run(&cps, &serde_json::json!({}), &format!("{HEAD}{angle}{SECTION}"));
        out.expect("posts").warnings.join("\n")
    }

    #[test]
    fn only_a_stated_true_reads_the_angle() {
        for flag in ["", "setupIndex = false;", "setupIndex = 1;", "setupIndex = \"true\";", "setupIndex = [true];", "setupindex = true;"] {
            let why = said(flag, ANGLE);
            assert!(why.contains("Side: its setup turns a rotary to 90") && why.contains("does not declare setupIndex"), "{flag}: {why}");
            assert_eq!(said(flag, ""), "", "no angle, nothing to read: {flag}");
        }
        assert_eq!(said("setupIndex = true;", ANGLE), "");
    }
}
