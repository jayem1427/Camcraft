## #10286 - A fixture in a turned block that a later setup takes over holds the post

**Decided.** Where the rest chain cannot cut the stock that a setup takes
over, the gate judges each fixture of that setup against the uncut block. A
block that stands turned off the machine axes is such a stock. A fixture that
is clear of the block, or that only touches it, does not hold the post. A
fixture in the block holds it by name as not judged, and the line names two
ways out: move the fixture clear of the block, or give the setup its own
stock. The code is in `fixture_carried/turned.rs`.

**Why.**
- The gate left such a setup out, because "a refused carry is refused by
  every op's own generation". That is not true. A drill operation does not
  read the rest, so it gives its path, and the program posted with a strap
  in the metal.
- A cut only takes metal away. So the whole block is enough to prove that a
  fixture is clear. It is not enough to prove a collision, so the line says
  "could not be judged", not "stands inside".
- The simulation can start in the block of a setup before (#10010). That
  block is asked too.

**Dropped.**
- Hold each fixture of such a setup. That refuses a right job, and moving
  the fixture is then no way out.
- Judge by the square box that holds the turned block. Its corners are air,
  and vise jaws on a turned block stand there.
- Cut a turned block on the grid. That is the repair that gives a full
  answer, and it is a new stock model.

**Cost to change.** Small: one file and one call. A stock model that cuts a
turned block replaces it.
