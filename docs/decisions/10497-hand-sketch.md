## #10497 - Sketches drawn by hand in CamCraft

**Decided.**

- **The sketch crate of SolidCraft does the work.** `solidcraft-sketch` (MIT OR
  Apache-2.0) holds the sketch, its constraints and its solver. CamCraft takes
  it as a git dependency at the one rev of the UI kit. Thus a sketch behaves as
  it does in SolidCraft, and there is one solver to repair. Its window code is
  tied to the document of SolidCraft and is not taken. The tools, the snap and
  the drawing are our own: `crates/sketcher` (no window, no document),
  `crates/ui/src/hand_draw.rs`, `egui_app/hand_draw_view.rs` and
  `egui_app/hand_draw_bar.rs`.
- **The rule of the two programs holds.** `xtask/two-programs.txt` does not
  change. The crate is a building block and not a part of the application:
  no session, no window, no MCP server and no command line of SolidCraft.
- **A sketch is a profile.** It lies on the top of the stock of its setup, as a
  DXF profile does, and its cut curves are the primitives of the profile. Each
  operation that takes a profile takes a sketch. Construction lines are left
  out.
- **Its zero is the work zero** when it is made. A size in the sketch is a
  coordinate in the program. A later move of the work zero does not move the
  sketch: it stays on the metal. `zero_note` then says where the work zero is,
  in the bar, on the Stock page and in the reply of the tool.
- **Picks follow curve ids.** An edit keeps the picks of the operations on the
  curves that are still there. A pick whose curves are gone is not guessed: the
  reply names the operation, and generation refuses it. A cut keeps its side of
  an open chain also when the way that the chain is drawn turns round.
- **Auto stays Auto, and a turned side is said.** The Auto side of a closed
  curve is its place among the others. When an edit deletes the outline round a
  hole, a cut in the hole becomes a cut round it. The reply and the status line
  name that operation. Its path is stale, so no program has it before Generate.
- **A size moves only what it names.** The solver spreads a change over each
  free point. With no other size in the sketch, a new corner radius moved the
  two lines of the corner, and the outline grew without a word. Thus the arc is
  put between its lines again, and the rest is held
  (`crates/sketcher/src/resize.rs`). A radius that needs more than a line is
  refused.
- **A new shape moves nothing that is there.** The pointer is moved onto level
  or upright. A line or a slot between two drawn points is held so only when it
  is so already (`hold_axis` in `crates/sketcher/src/draw.rs`).
- **One edit of a sketch is one undo step** in the document. In the open
  sketch, undo is the undo of the sketch. A save, a post and a close finish the
  open sketch first.
- **Project file version 120**, only for a file that holds such a sketch. An
  older reader would drop the sketch without a word, so it must refuse the file.
- **A new cut on a profile with no model starts on the stock top**, one
  stepdown deep (`seed_on_profile`). Before, its heights asked for a model that
  is not there. This applies to a DXF profile too.
- The agent tool is `draw_sketch`.

**The new dependency.** `camcraft-app` and `camcraft-ui` import
`camcraft-sketcher`. The app stores the sketch in the document and the window
draws it, so the type cannot be passed in. A change of `camcraft-sketcher`
rebuilds the two. `solidcraft-sketch` does not build without its kernel
feature, so `Cargo.lock` takes a second copy of solidcore (the SolidCraft one,
beside the one of `crates/kernel`). CamCraft calls no function of that kernel.

**Considered and dropped.**

- A solver of our own: a second solver with other answers than SolidCraft.
- The sketch window of SolidCraft: it needs `solidcraft-engine` and
  `solidcraft-ui-egui`, which are the application.
- Typed segments only (#3202): a different need, for work from a paper print.
  It can use this model later.

**Not built.** Splines, ellipses, text, patterns and mirror. Tangent arcs in a
run of lines. Sketches on a plane other than the stock top. Linked parameters
and expressions.

**Cost to change later.** The file holds the sketch in the serde form of
SolidCraft. A change of that form needs a step of our project file. The curve
ids are in the file, and the picks follow them.
