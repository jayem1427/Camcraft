## #5797 - A tilted (3+2) operation takes picked faces and edges

**Decided:** The pick walk projects each pick through the frame of the tilted plane, the same door that the material goes through. So a pick lies where the cut runs.

- Face, 2D Contour, 2D Pocket, 2D Adaptive, 2D Offset, Slot, 2D Chamfer, Circular, Engrave, Trace and V-Carve read their picks on the plane. The list is in one place, `operation/tilted_picks.rs`. Generation, the area controls and the preview ask it.
- Two picks stay refused, by the old words: a DXF sketch pick (it is read as plan XY) and the edge of a Trace that follows an edge (it rides in the setup's own frame).
- Heights from the selection are measured along the tool axis, and read to 1e-5 mm. A feature vertex is kept on a 1e-6 mm grid of the model's axes. Along another axis a flat floor then reads up to 1e-6 mm off, and the level ladder cut that as one more level.
- The pick door, Select all, Extend to loop and the ring note of a chip judge a pick along the tool axis too.
- The open edges of a pocket floor and the open-edge band work on the plane.
- The viewport draws the region on the plane itself (`plane_region_of`) and not its world shadow lifted back. At 90 degrees the shadow has no area, so nothing was drawn there, for a whole model too. `region_of` is still the world shadow.

**Why:** On a 4-axis mill the faces to pick are the indexed ones. Without picks, the user typed the numbers or gave each face its own setup.

**Considered and dropped:**

- To project the picks on the setup's XY and turn the result. At A90 a face has no area there.
- To let each kind decide. A kind that is not in the list would cut a plan outline in silence.

**Limits:** The stock simulation does not judge a tilted program. The move laws do, and the tests compare each kind with the same cut upright. On a plane that is not square to the machine, the shank law reads the box corner of the stock and the part as the stock top, so a tool with a thick shank can be held there with or without picks. That law is not changed here.

**Cost to change later:** one list and the `frame` argument of the pick readers. No stored field and no file format changes. No stamp changes: each such operation was refused before, so no cached path exists.
