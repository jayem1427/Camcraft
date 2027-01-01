## No issue yet - A setup can share a clamping and state the angle of a rotary

A hole, a thread, a 3D pocket and a 3D finish carry no tilt. On a mill with a
rotary, they could be cut on one side of the part only. A turned setup cut the
other sides, but the program stopped for a re-clamp and wrote the rotary at 0.

**Decided.**

- A setup can state `index`: the name of a rotary and the angle word that the
  control reads. It also names the setup that clamps the part (the existing
  link of #316). The part then sits turned in the setup (the existing part
  alignment of #326), so each kind that a turned setup takes works there.
- The machine file states the axis, the direction (`axis`, `sign_convention`)
  and the travel. No letter is special.
- One command writes the angle, the link and the alignment. While a setup
  states an angle, no other command turns its part.
- The gate works the turn out again from the angle. It refuses a setup whose
  alignment, work zero, work offset, machine or post no longer agrees with the
  setup that clamps the part, and a work zero off the rotary's line.
- The stream states the angle in two PARAMs before the section. A script
  declares `setupIndex = true` when it reads them. A script that declares
  nothing is refused. LinuxCNC declares it.
- Two setups of one clamping have no stop between them.
- Each fixture of the first setup has a copy in the turned setup, or the program
  is held with the names of those that have none. A copy is known by its shape
  (facets, area, volume). Its place is the user's word, as for each fixture.
- A copy that stands on the part as in the first setup is judged there, where
  the stock is exact. A turn that is no quarter turn leaves the carried stock
  with no continuous history, and a chuck that touches it was held (#8503).
- A project with an angle is written as version 119, so that an older CamCraft
  refuses the file. It would post the turned setup at 0.

**Why.** The moves of the setup are upright. So canned cycles, arcs, the
simulation, rest machining and the collision checks work with no new code, and
one thing only is new in the program: the angle.

**Dropped.**

- *A tilt on each of the five kinds.* Five generators, no canned cycles, and
  hole detection along a second axis.
- *Work the angle out from the part alignment.* An alignment that the user
  turned by eye would turn a rotary. The angle must be a statement.
- *Carry the fixtures round with the part.* A vise and a chuck turn in
  different ways. #5436 asks for one hold whose fixtures follow the turn. This
  change does not do that, and does not close that issue.

**Limits.** One rotary, and it turns the part. Two rotaries, a head that
tilts, and the other post scripts are later steps.

**Cost to change.** Medium: the field is in the project file.
