//! `play_simulation`: the transport of Simulate for a timing run of a live
//! window with nobody at the mouse. View state only, as the transport is: no
//! command, no undo step, no change of the document. It is no tool of the
//! agent's list: `camcraft-cli --ui call play_simulation '{"playing": true}'`
//! is for the one who measures. Each call answers what the window does now.
//! Provenance: our own design.

use serde_json::{Map, Value, json};

use crate::state::{Sim, State};

pub(crate) const NAME: &str = "play_simulation";

/// `{"open": bool, "playing": bool, "t": seconds, "speed": factor}`, each optional.
pub(crate) fn answer(state: &mut State, args: &Map<String, Value>) -> Result<Value, String> {
    let (mut open, mut next) = (state.sim.is_some(), state.sim.unwrap_or(Sim { playing: false, ..Sim::new() }));
    for (key, value) in args {
        let refused = || format!("{NAME}: \"{key}\" cannot be {value}");
        let number = || value.as_f64().filter(|n| n.is_finite() && *n >= 0.0).ok_or_else(refused);
        match key.as_str() {
            "open" => open = value.as_bool().ok_or_else(refused)?,
            "playing" => next.playing = value.as_bool().ok_or_else(refused)?,
            "t" => next.t = number()?,
            "speed" => next.speed = number()?,
            _ => return Err(format!("{NAME}: unknown argument \"{key}\"")),
        }
    }
    let changes = ["playing", "t", "speed"].iter().any(|k| args.contains_key(*k));
    let total = crate::egui_app::shell::cached_script(state).total;
    next.t = next.t.min(total);
    state.sim = (open || (changes && !args.contains_key("open"))).then_some(next);
    let play = state.field_play.as_ref();
    Ok(json!({
        "open": state.sim.is_some(),
        "playing": next.playing && state.sim.is_some(),
        "t": next.t,
        "total": total,
        "speed": next.speed,
        "preparing": crate::play_precalc::holds_playhead(state),
        "stock": play.and_then(|p| crate::play_precalc::precalc_readout(&p.precalc())),
        "stock_pictures": play.map_or(0, |p| p.published()),
        "frames": state.frame_rate.report_line(camcraft_app::clock::Instant::now()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transport_opens_moves_and_closes_and_the_document_stays() {
        let mut state = State::new();
        let before = state.doc_version;
        let mut call = |args: Value| answer(&mut state, args.as_object().expect("object"));
        assert_eq!(call(json!({})).unwrap()["open"], json!(false), "a question changes nothing");
        let on = call(json!({ "playing": true, "speed": 4.0 })).unwrap();
        assert_eq!((&on["open"], &on["playing"], &on["speed"]), (&json!(true), &json!(true), &json!(4.0)));
        assert!(call(json!({ "t": -1.0 })).is_err());
        assert!(call(json!({ "sped": 1.0 })).is_err());
        assert_eq!(call(json!({ "playing": false })).unwrap()["playing"], json!(false));
        assert_eq!(call(json!({ "open": false })).unwrap()["open"], json!(false));
        assert!(state.sim.is_none() && state.doc_version == before);
    }
}
