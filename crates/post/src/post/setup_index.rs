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
