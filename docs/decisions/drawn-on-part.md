## Clearing spirals and outlines are drawn from the part

**Decided.** CamCraft draws two profiles from a part by itself: the path of a
tool's centre that spirals in round it, and its outline at a distance. Both come
from numbers. There is still no sketch editor.

- **A drawing is a profile.** It is a `Sketch` entity on the top of its setup's
  stock with a `drawn` record. Each operation and boundary that takes a profile
  takes it, by the same code.
- **The part is read above a depth.** What of the part stands more than 0.01 mm
  above the stated depth under the stock top is what is drawn round.
- **The spiral goes round the convex hull.** Each round comes in by one
  stepover, so the cutter never takes a wider bite than that. In a hollow the
  rounds would close on themselves: a grid model of a 20 mm notch gave a slot cut
  over the full width. So a hollow is bridged, and the row says how much stays.
- **It starts clear of the stock and ends with one whole round** at the tool's
  radius plus the stock to leave. The last round steps in by 0.02 mm, so that
  two rounds never share a joint and the path is one line.
- **A 2D Contour cuts the spiral** along its picked chain. A Trace is held by the
  mark law below the tool's radius. `AddSpiralCut` adds both in one undo step.
- **Out of date cuts nothing.** The record has a digest of the part, its place in
  the setup, the stock and the tool's diameter. When it does not match,
  `sketch::world_pose` gives nothing, the operations go stale, and each door
  refuses by name until "Draw again".
- **A redraw keeps the picks it is sure of**: a drawing of one line before and
  after. It moves the bottom of a contour that stood at the drawing's depth.

**Why.** Around an open outside there is no adaptive operation that fits, and a
hand-made spiral in a CAD program has to be made again for each change.

**Considered and dropped.** *Redraw by itself*: a toolpath source would change
without an act of the user, outside undo. *Offsets of the real outline*: they
pinch in hollows. *Free lines and a constraint solver*: that is a CAD program.

**Limits.** One tool for each spiral: draw a new one for another tool. The hull
is the part's own; fixtures are not read, and Verify is what finds them. An
outline leaves the holes of a part out.

**Cost to change.** The project file writes version 123 only when it holds a
drawn profile.
