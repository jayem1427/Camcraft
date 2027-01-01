## No issue yet - One drilling operation for the holes of each rotary angle

With a setup angle, a user still made one setup and one drill operation for
each side of a part, and changed a feed in each of them.

**Decided.**

- A Drill, a Bore or a Thread operation has "other angles". One command finds
  the holes of its diameters that the rotary can turn up. It makes the turned
  setup and one line (an operation) for each angle.
- A line keeps its holes, its setup, its path and its row. It reads the tool,
  the source and the settings from the first operation each time that it is
  read (`OperationMeta::angle_of`). So no second copy can disagree.
- An edit of a setting on a line is refused, and the refusal names the first
  operation. The first operation cannot be deleted, retyped or moved to a
  different setup while it has lines.
- A hole is found in the mesh as the rotary holds it at that angle, by the
  same recognition as Detect holes. The wall edges give the angles to look at,
  so a hole at 37.5 degrees is found too.
- A through hole has one line: the first operation, else the angle nearer to
  zero.
- A hole that starts inside the part belongs to the angle where it opens to
  the outside. Example: the far wall of a cross bore. The first operation has
  such a hole in its list, because Detect holes puts it there. If its head
  pocket is on the other side, or if material stands over it, the same undo
  step moves it to the line of that angle. A plain one stays, because one pass
  through two walls keeps the holes in line; a note says how to move it. The
  first operation keeps at least one hole.
- A setup that stands one turn away (A270 for A-90) is used, if the rotary
  reaches it. No second setup is made for the same side.
- The command runs again after the part changed. It keeps a line that fits.

**Why.** Each angle stays an operation in a setup. The checks, the simulation,
rest machining and the post need no exception, and drill cycles stay.

**Dropped.**

- *One operation with a list of angles.* Each of some 40 readers of the
  operation list (the checks, rest machining, the simulation, the posts) would
  have to take it apart again. Pattern folders show that cost.
- *Copies that the command keeps equal.* One edit door that forgets them
  gives two angles with two feeds.

- *Each such hole goes to the other side.* The two ears of a fork are drilled
  in one pass, and the user has listed both.

**Limits.** The part is one model. The fixtures of the first setup are not
turned with it: the user adds a copy of each to each turned setup, and the
program is held until each one is there.

**Cost to change.** Low: one optional key beside the operation.
