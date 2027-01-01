# Sketches drawn by hand in CamCraft

Asked for in the fork: proper sketch tools, as in SolidCraft, inside CamCraft.

## Decision

- **SolidCraft's own sketch crate does the work.** `solidcraft-sketch` (MIT OR
  Apache-2.0) holds the sketch, its constraints and its solver. CamCraft takes
  it as a git dependency at the revision the UI kit is taken at, so a sketch
  behaves as it does in SolidCraft. Its window code is not reusable: it is tied
  to SolidCraft's document. So the tools, the snapping and the drawing are our
  own, in `crates/sketcher` (no window, no document) and
  `crates/ui/src/hand_draw.rs` with `egui_app/hand_draw_view.rs`.
- **A sketch is a profile.** It lies on the stock top of its setup, like a DXF
  profile, and its cut curves are the profile's primitives. Each operation that
  takes a profile takes a sketch. Construction lines are left out.
- **Its zero is the work zero** when it is made, so a size in the sketch is a
  coordinate in the program.
- **Picks follow curve ids.** An edit keeps the picks of the operations on the
  curves that are still there. A pick whose curves are gone is not guessed: the
  operation is named, and generation refuses it.
- **One sketch edit is one undo step** in the document. In the open sketch, undo
  is the sketch's own. Saving, posting and leaving the document finish the open
  sketch first.
- **Project file version 124**, only for a file that has such a sketch.
- Agents have the tool `draw_sketch`.

## The laws of the drawing

- An edit that the solver refuses changes nothing, and the reason is shown.
- A constraint that a tool adds by itself (level, upright) is left out when it
  does not hold. A typed size is a dimension that stays.
- The pointer snaps to, in this order: a point, the middle of a line, a
  crossing, a corner or centre of the part, a curve, an edge of the part, the
  grid.

## Not built

Splines, ellipses, text, patterns, mirror and tangent arcs in a run of lines;
sketches on another plane than the stock top; parameters and expressions that
stay linked.
