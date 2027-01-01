## B3 - floor stock on 2D Adaptive

**What was decided.**

1. 2D Adaptive has the `floor_stock` of Face, 2D Contour and 2D Pocket (#4718), with both methods:
   the last level stands on Bottom Z plus the allowance, and **Stock to leave** keeps the walls. The
   path is the path to a Bottom Z raised by it, move for move.
2. The project file has a new conditional step, 121 (120 on the branch of this change alone), and the cut recipe library version 6. The
   readers of project versions 98 to 118 and library versions 2 to 5 know the key on the other three
   kinds only. They would drop it from a 2D Adaptive and cut down to Bottom Z.
   Dropped: version 98 and version 2 for the fourth kind too, for that reason.
3. The migration of a retired 2D Pocket Adaptive (#1517) carries the allowance. It turned it off and
   asked for a review.
4. The levels of a 2D Adaptive with an allowance do not read the stock along the plan
   (`top_stock::along_list`), as for 2D Contour. They keep the plain reading.
