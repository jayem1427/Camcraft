## B16 - a slope range on 3D Finish

**What was decided.**

1. 3D Finish has `slope_from` and `slope_to`, in degrees from horizontal, 0 and 90 by default. The
   default range writes no key, digests no byte and changes no path.
2. The finished path of the whole pattern is cut to the moves whose ball touches ground in the range
   (`finish_slope::cut`). It reads the contact of the ball with the model, not the XY of its centre.
   Dropped: an XY mask of the faces in the range. Beside a fold the centre stands a part of a radius
   over the other face, so a mask spills onto it, as picked faces do. Dropped: a range inside each
   pattern. There are 18, and some have a slope rule of their own that must stay.
3. A point that touches two faces within 0.005 mm belongs to both, so a fold and a face at the limit
   are in the pass on each side. A move in the air goes with the cut that it serves.
4. The checks for hidden rest read the plan view of the ground in the range. Steep ground that stands
   along the tool axis has no plan view; with nothing else in the range the whole scope stands.
5. The scallop note reads the same scope. Two kept parts of a path with uncut ground of less than a
   ball diameter between them gave a scallop on that ground. This also holds for an operation with
   picked faces or an area. Before, a cusp outside those could be named. The note never holds a post.
6. The boundary pass, and a flat or bull-nose Waterline, refuse a range by name. Neither reads it.
7. The project file has a conditional step, 122, and the cut recipe library version 7 (120 and 6 on the branch of this change alone). An older reader
   drops the keys and the pass then cuts every slope.

**What it costs.** The whole pattern is planned first, so a narrow range takes the time of the full
one. The tool can lift more often along a border that the pattern crosses.
