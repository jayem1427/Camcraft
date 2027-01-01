## #9234 - SolidCraft sketches are linked to the part and follow it

**Decided.** CamCraft reads the sketches of a SolidCraft design (`.sc`) and
links the ones the user chooses. It has no sketch editor of its own.

- **A linked sketch is a profile.** It is a `Sketch` entity of one setup with a
  `part` record. Each 2D operation and boundary that takes a profile takes it,
  by the same code. For another setup the sketch is linked there again.
- **It lies on the part.** Its place is the plane it was drawn in, moved as the
  setup holds the part. The stock does not move it, and `MoveSketch` refuses it.
- **Only a level plane is cut.** A profile is read in XY. When its plane is more
  than 1e-6 rad from square to the tool axis, `sketch::world_pose` gives
  nothing and each door refuses by name. The view still draws it.
- **Curve ids carry the picks.** A pick is a `ChainId`, a hash of the geometry,
  so it dies when a line moves. SolidCraft never uses a curve id of a sketch
  twice. On an update, a chain follows when all its old curves are in exactly
  one new chain, open or closed as before, with no other old chain joined to
  it. With the same curves the operation only goes stale. With a new curve it
  also asks for a review. Any other case is a lost pick: it is named, it is not
  changed, and generation refuses it.
- **Left and Right are the drawing's own.** They are read on the sketch's front,
  as SolidCraft shows it. So a cut stays on its side of the metal when the part
  is turned over in the setup. When the sketch's own plane is turned over in the
  design, the cut is mirrored with the drawing and also asks for a review.
- **A changed part makes the cuts stale.** An operation on a linked sketch is
  judged against its part, so its stamp holds the part's geometry too.
- **One undo step.** The body, the sketches and the picks change in the one
  `UpdateModel` of the re-import.
- **A sketch that is gone cuts nothing.** When the design no longer gives a
  sketch, the profile keeps its drawing and a `lost` reason, and has no place.
- **The link is saved, the list is not.** The project keeps each linked sketch
  with its curves, so a job opens without the design file. The sketches that
  can be linked are read from the file when asked, and only while its SHA-256
  is the one the model was read from.

**Why.** The drawing already exists in the design, at the right height. A DXF
loses the height, the link and the curve ids. A second sketch editor would be a
second truth of the same drawing.

**Considered and dropped.** *Ask the running SolidCraft for the sketch*: a job
must open without it. *Solve the sketch here*: the design file holds the
solved curves. *Match chains by nearness*: that guesses. *One sketch entity
for all setups*: each reader of a profile asks for the setup it is in, and a
sketch that is level in one setup is not in another.

**Limits.** Tilted planes, sketch text and 3D curves are not cut. Splines,
ellipses and conics are laid as arcs within 0.001 mm; lines, arcs and circles
are exact. A boundary on a sketch is refused in a turned or tilted setup, as it
is for a DXF profile.

**Cost to change.** The project file writes version 120 only when it holds a
linked sketch. Curve ids are in the file, so a different follow rule needs no
new file version.
