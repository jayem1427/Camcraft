## No issue yet - The top of the part is no floor of a 3D Pocket

**Decided.** A flat face that stands 0.000001 mm or less under Top Z is the top
of the part, and 3D Pocket makes no level for it. The allowance is the one of
#5795 for the corners of one flat face.

**Why.** A turn of the part moves the corners of its top face by a rounding
error, and Top Z stands on the highest one. The rest of the face then read as a
floor under Top Z, and the tool made one more pass over the finished top.

**Dropped.** Rounding the turned mesh: each reader of the part would see it.

**Cost to change.** Low: one comparison.
