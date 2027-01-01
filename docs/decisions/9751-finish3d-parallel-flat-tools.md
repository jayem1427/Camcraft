## 9751 - 3D Finish Parallel with a flat end mill or bull-nose

**What was decided.**

1. The Parallel pattern of 3D Finish takes a flat end mill and a bull-nose, at a stated stepover.
   Lines over flat and shallow ground are what these tools are for. The other patterns still refuse
   them by name; each of them plans with the centre of a ball.
2. Each line is the drop of the cutter's own shape on the mesh (`ShapedDrop`, #7523, with the tool
   upright). Every cut is swept whole against the mesh before it is kept. Dropped: the ball raster on
   a ball of the same diameter. It leaves flat ground with cusps and stands off each wall foot.
3. The lines cut steep ground too, and there are no rings. A raster with rings needs one border that
   both shapes agree on, and these tools have none yet. `waterlines` must be off, and the refusal
   says so.
4. No stepover is derived from the cusp height. On level ground a flat end mill leaves no cusp at all,
   and across a slope it leaves a step that the cusp height cannot give. Auto is refused by name.
5. Law (f) measures the rest of these lines as it does for the Waterline (`shaped_rest`), with the
   stepover for the stepdown. A missed line, or stock in an inside corner that the cutter cannot
   form, holds the post. Dropped: to leave it unmeasured, which holds every post.

**What is not done.** Area controls, picked faces, "Do not touch" items, start and exit points, ramps,
a stock to leave and a slope range are refused, as with the Waterline of these tools.
