+++
title = "Setups"
description = "Stock, work offsets, machines, posts and fixtures, per setup."
weight = 1
aliases = ["guide/setups/"]
+++

A setup holds the stock, work offset, machine, post, fixtures and tools
for one clamping. A new document starts with one setup, and **New setup** in
the setup's menu adds another. An empty setup with no inherited machine uses the Machines Library's **Set as default** machine.
Failed and suppressed operations count. **Issues** explains skipped or refused
defaults while the setup is in the open project and has no machine.

## The setup in the browser

Each setup {{ <icon name="tree-setup" /> }} is one row in the browser, with its machine and its post under
its name and its operations below it. The radio, shown when there is more than
one setup, marks the active one. Hover over the row to read its stock size,
its work offset, and how many tools and fixtures it has.

A click on the row shows the setup's page. The fields of the page work on the
active setup, so the page of another setup shows one button, which makes it
active. The radio, and a click on the setup's Stock, Work zero, Tools or
Fixtures row, make it active too. A click in the view for an operation of a
setup that is not active picks nothing, and the status line names both setups.

The page has five groups that open and fold:

- {{ <icon name="tree-machine" /> }} **Machine:** the setup's machine and its {{ <icon name="act-post" /> }} post. `Change...` opens the
  window of each. The machine can follow the document's machine or be the
  setup's own. **Load machine (.mch)** and **Load post (.cps)** load a file
  of yours. In the browser build, a machine or post file that you load lasts
  for the session and is marked **(this session)** in the lists. Loading a
  file whose machine name is already taken, with different text, is refused
  and the original stays available. A single machine or post file over 32 MiB
  is refused before the browser reads it.
  On a machine that turns the work on a rotary, the Machines window also
  states the setup's WCS origin from the rotary pivot, which the post needs:
  see [Index swing](@/guide/multi-axis/checks.md#index-swing).
- {{ <icon name="tree-stock" /> }} **Stock:** the setup's stock. The first import proposes a block around the
  model. No operation generates from it until you click **Use this stock** or
  change it.
- {{ <icon name="tree-wcs" /> }} **Work zero:** the setup's work offset and the point that it sits on.
- {{ <icon name="tools" /> }} **Tools:** the tools this setup's operations use, in change order.
- {{ <icon name="tree-fixture" /> }} **Workholding:** vises, clamps and other workholding, imported or placed
  from the fixture library. See [Workholding and fixtures](@/guide/set-up/workholding.md).

The header of each group is a checklist: a tick for what is set, a ring for
what is not set yet, "!" where a row of the Issues card or a line under the
header needs a look, and a dash for workholding when there is none. A tick
says that a value is set, not that a check passed. A machine that you did not choose reads "default".

The menu of the setup opens with a right-click on its row, or with the button
at the top right of its page. It makes and deletes setups, regenerates, posts,
writes setup sheets, adds pauses and copied operations to the program, and
hides the stock or the work zero.

![CamCraft setup overview showing browser tree, part, stock outline, work offset, and generated 2D toolpaths](../../../images/guide/setup-overview.png)

## Browser groups

Models can be organised in persistent **model groups** in the browser. A
group has a stable key (`ModelGroup1`, `ModelGroup2`, ...) that never
changes and a display label that you can rename. A model belongs to at most
one group, and a group holds no geometry: it is never a source of an
operation, and it does not change stock, simulation or posted output.

Right-click a model and, under **Group**, choose **Add to group…** (it
offers **New model group…** and the existing groups), **Move to group…**
or **Remove from group**. Right-click a group row for **Rename**, **Add
models…**, **Hide group** or **Show group**, and **Delete group (keep
models)**. A group row opens the Model Group page; it selects the group
and not its members. An expand toggle on the row shows or hides the
members. **Hide group** hides the members in the view on top of each
model's own eye, so a model that you had hidden stays hidden when the group
is shown again. Deleting a group keeps its models, and undoing the delete
of a model puts it back at its place in its group.

Groups are saved in the project file, and a file without groups is
unchanged. The MCP tools `create_model_group`, `rename_model_group`,
`set_model_group_members`, `delete_model_group`, `move_model_to_group` and
`remove_model_from_group` do the same as the browser, each as one undo step.
Group transforms, copies, arrays and nested groups are not part of this
release.

## Place a DXF profile

A DXF drawing is a profile on the stock of one setup, not a solid model.
Create the stock first. On the **Stock** page, open **DXF profiles** and
choose **Add DXF profile…**. In the desktop app you can also drop one
`.dxf` file onto the window to import it onto the active setup's stock.
A drop without stock is refused: "make a stock first (the Stock row of the setup, in the Browser)".
Browser drops are refused; use the desktop app for this workflow.

The automation commands `import_dxf` (MCP) and
`cam.importDxf(path, { setup, units, join_tol, name })` (script) place it
on the stock top at the stock origin. For box and cylinder stock, that
origin is the XY centre. A moved or resized stock carries its profile.

Each profile row has **Profile X**, **Profile Y** and **Profile angle
(deg)**. Choose **Place profile** to apply the placement, **Hide profile**
or **Show profile** to change visibility, or **Delete profile** to remove
it. For example, X 10 mm, Y 5 mm and angle 90 place the drawing 10 mm
across and 5 mm along the stock face, turned a quarter turn.
The automation equivalent is `move_dxf_profile`. The profile stays on
that face; it has no independent Z move. Import, placement and deletion
are undoable; hiding is view state.

A drawing without units waits at **DXF units**, showing its width and
height under both readings. Choose **Millimeters** or **Inches** from
the drawing's intended units. **Cancel** places nothing; CamCraft never
guesses the units. Automation refuses the import until units are stated.
Read the import summary for skipped DXF items.

Two drawing faults no longer cost the whole outline. A repeated polyline
vertex (a zero-length segment) is skipped and counted in the import summary
as "zero-length polyline segment", where it used to refuse the drawing. A
line or arc whose ends lie within the join tolerance is refused by name on
its own, and its neighbours join only where their own ends lie within the
tolerance, so the rest of a closed outline keeps its loop and a wider gap
stays open.

**Edit the chains of a profile.** Each DXF or SVG profile row on the Stock
page has two actions, the same undoable commands as the MCP tools. Tick
chains, type a target layer and choose **Move chains to layer**: a new
layer name makes the layer. **Split into parts** turns the profile into one
profile for each part. A refusal ("DXF profile chains not moved: ..." or
"DXF profile not split: ...") shows on the page and changes nothing: for
example a blank layer name, no ticked chain, or a profile of one part.

DXF import expands blocks. Each INSERT places the lines, arcs, circles,
splines and ellipses of its block. The placement can move, turn, scale and
mirror the block, and can repeat it in rows and columns. Nested blocks
are read to 8 levels. Unequal scales, and splines and ellipses at each
placed size, become tangent arcs within 1 µm. A block that contains
itself, a missing block and too many copies are refused by name. A
damaged file that hides an MPOLYGON or a 3D surface record in a section
without geometry is refused, not read without that record.

**Supported operations:** 2D Contour, 2D Chamfer, Trace and Engrave can
generate from a whole profile or selected chains or layers. Chamfer requires closed
chains. 2D Pocket, 2D Adaptive and 2D Offset require picked closed chains
or layers and refuse a whole profile as their source.
Slot and Trochoidal slot require one picked chain; Wire Contour
requires one picked closed chain. Each kind keeps its own tool, stock and
geometry checks. Other kinds refuse profile generation by name. See
[DXF profiles](@/guide/operations/operations-2d.md#dxf-profiles) for the
remaining milling limits. A 3D operation needs a solid model. Model-top
and model-bottom heights have no value for a profile; use stock or fixed
references.

**Breaking file change:** profiles require project format version 71 or
later. A build that reads only version 70 or earlier refuses a newer file
instead of opening the setup without its profiles. Keep an older copy
when you need to return to an older build.

## Draw a sketch

On the **Stock** page, find **Profiles** and choose **New sketch**. Make the
stock first: the sketch lies on its top. The view turns to look straight down,
and a bar with the tools opens. The zero of the sketch is the work zero, so a
size in the sketch is a coordinate in the program. When you move the work zero
later, the sketch stays on the stock. The bar and the **Stock** page then say
where the work zero is in the sketch. They also say it when the setup has no work
zero that looks straight down on the stock.

1. Take a tool and click in the view: **Line**, **Rectangle**, **Centre
   rectangle**, **Circle**, **Arc**, **Centre arc** or **Slot**. The pointer
   snaps to points, midpoints, crossings, the edges and corners of the part and
   the stock, and to the grid.
2. Type a size while you draw. **Tab** goes to the next number and **Enter**
   takes it. A typed size stays as a dimension.
3. Use **Dimension** to add a size later: click one or two things, click where
   the size goes, and type it. Double-click a size with **Select** to change it.
4. Pick lines with **Select** (hold Ctrl or Shift for more than one) and choose
   a constraint such as **Horizontal**, **Parallel**, **Tangent** or **Equal**.
   Drag a line or a point to see what can still move. White lines are held.
5. **Trim**, **Offset** and **Fillet** change what is there. **Part edge**
   copies an edge of the part into the sketch. **Construction** turns lines into
   guides that are not cut.
6. Choose **Finish sketch**. The sketch is in the job as one undo step, and the
   2D operations take its outlines as they take the chains of a DXF profile.

Each tool shows its key letter in its tip. **Esc** leaves the tool, Ctrl+Z is
undo in the sketch, and **Delete** removes the picks.

To change a sketch, choose **Edit sketch** on its row. The operations on it
follow its lines and must be generated again. An operation whose line is gone is
named, and asks for a new pick.

The automation command is `draw_sketch`.

## Draw a clearing spiral or an outline from the part

On the **Stock** page, open **Advanced** and find **Draw from the part**. Make the stock first.

- **Clearing spiral** is the path of the tool's centre that clears the stock
  round the outside of the part. Choose the part and the tool, and give the
  depth below the stock top, the stepover per round and the stock to leave on
  the wall. **Add spiral and its cut** draws it and adds a 2D Contour that cuts
  it, in one undo step. Set the stepdown, feed and speed on the 2D Contour
  before you generate it.
- **Part outline** is the outer outline of the part at a distance, as a closed
  profile for a contour or a boundary. Choose **Draw only**.

The depth also says what of the part is drawn round: only what stands above it.
For a boss on a plate, give the depth of the plate's top.

The spiral starts off the stock. It comes in by one stepover with each round and
ends with one whole round at the wall. It goes straight past the hollows of the
part's outline; the profile's row says how much stays uncut there.

When the part, the stock or the tool changes, the profile's row says so, and
operations on it are refused until you choose **Draw again**. They keep their
picks and have to be generated again. To change a number, type it on the row and
choose **Draw again**. Fixtures are not read when the spiral is drawn; run
Verify to find a clamp in its way.

The automation commands are `draw_on_part`, `add_spiral_cut` and
`redraw_on_part` (MCP).

## Typed text as outline shapes

Outline text makes closed letter shapes in a **TrueType** font. It is
different from the single-line strokes used for engraving text. A letter's
inner loop, such as the hole in O, stays a hole. The shapes are stored in
the project as a profile on the setup's stock top; the font is not needed
to reopen that profile.

There is no desktop outline-font dialog or font picker yet. Create
the stock first, then use an [MCP agent](@/guide/automate/mcp.md) connected
to the app to call `insert_outline_text`. For example, the tool arguments
below place the left end of the baseline 10 mm across and 5 mm along the
stock top from its origin. Replace the font path with a file on the
computer running CamCraft:

```json
{
  "font": "/path/to/font.ttf",
  "text": "PART 01",
  "height": 7,
  "position": [10, 5],
  "angle": 0,
  "letter_spacing": 0,
  "name": "Part label"
}
```

`height` is the font's cap height in mm, from 0.5 to 1000. `angle` turns
the baseline counterclockwise in degrees when seen from above.
`letter_spacing` adds a gap in mm between letters. Use a `.ttf` file or
an `.otf` file with TrueType outlines. CFF outlines, font collections,
missing characters, crossing or touching outlines, and empty text are
refused by name. The setup must have stock.

The result appears with the other **DXF profiles** on the Stock page.
Use **Profile X**, **Profile Y**, **Profile angle (deg)** and
**Place profile** to move it as described above. Insertion is one undo
step. Saving the project keeps the closed shapes. The supported profile
operations and their limits above also apply to outline text, including
the sampled-region overlap rule for 2D Chamfer. For
example, 2D Contour can follow a letter outline, or 2D Chamfer can break
its closed rim; neither operation treats the outline as a solid part or
grants permission to cut a kept part. A 2D Pocket, Adaptive or Offset
clears the picked closed chains of the letters. A letter's inner loop
(for example in "O") is an island only when it is picked too.

## Typed text for engraving

Type the text on the Engrave operation page: see
[Engrave: Typed text](../../operations/operations-2d/#typed-text). On
the **Stock** page, in the profiles group, **Add text…** opens the same
form. **Insert text** makes an undoable profile; choose it as the
**Source** of an Engrave operation. The control is off while the setup
has no stock, and a refused text stays in the form for you to correct.
Opening or starting another project clears the text draft.

## Linked models

A desktop model import from a file records a link to that source file.
When that file changes, CamCraft imports it again through the normal
import command. This keeps the model
identity and makes dependent toolpaths stale. Regenerate and verify the
job after a source change. By default, nothing generates or posts
automatically.
The import is one undo step. Undo keeps the old model until the file
changes again. A missing or unreadable file keeps the model and reports
the problem on the status line.

To make the toolpaths follow without a click, turn on **Regenerate
toolpaths when a linked model changes** on the **Tools and import** page
of **Settings**. It is off by default. When it is on, CamCraft waits until
the file has not changed for about a second, imports it again, and then
regenerates the operations that the change made Stale, as **Regenerate all
stale** does. An operation that was Stale before the change is left for
you. An operation that cannot be regenerated keeps its old toolpath, stays
Stale and is named on the status line. Nothing is posted or saved. The
regeneration is its own undo step after the import. If the file changes
while a regeneration runs, CamCraft lets it finish and then imports the
file and regenerates again.

A model from a SolidCraft `.sc` file keeps its picks across such a
re-import where it can. A face or patch pick follows the face with the
same SolidCraft name, and an edge chain pick follows the chain that runs
between the same named faces on each side. A pick follows only when the
names leave no doubt. A pick that cannot follow stays as it was, the
re-import report names it (an edge as, for example, `edge 'F2:bottom |
F2:side:a'`), the operation reads as needing review, and generation still
refuses the lost pick by name.

A STEP file has no such names, so after a re-import each pick follows the
surface it lies on. A face pick follows when the new part has one face on
the same plane, cylinder or cone, in the same place and with the same faces
beside it. An edge pick follows when both of its faces do. So a longer part
keeps the pick of its top, and a hole that moved loses the pick of its wall.
An operation with a pick that followed reads as needing review. Any doubt
loses the pick: it stays as it was, and the re-import report names it with
its operation and the reason. A corner pick does not follow.
When the whole part only moved from its origin in the file, every pick moves
with it, a corner too, and the review line says how far: check the work
offset. An STL or OBJ model keeps a
pick only while its own geometry is unchanged, and the report names each
pick that it lost. Pick those again.

**Save As** into another folder keeps each relative link on the same file.
Before the save, CamCraft writes each relative link again relative to the
new folder (`parts/x.stl` saved from `old/` into `new/` becomes
`../old/parts/x.stl`), as one undo step that enters the history only when
the save succeeds. A failed save puts the links back. Absolute links and a
save into the same folder do not change, and neither does the first save of
a project that was never saved. A link that cannot be written relative (a
file on another drive, or a folder that cannot be read) becomes the
absolute path. The window, the script `cam.save` and the MCP `save_project`
all do this, and the status line says how many links it wrote again.

To stop updates, right-click the model in the browser and choose
**Unlink from** followed by its filename. Undo restores the link. MCP `set_model_link` can
link to another path or clear the link. A moved source file needs a new
link; there is no Link to file control in the window yet. See
[opening a file from the command line](@/guide/automate/cli.md#open-a-file-in-the-window).

## Work offset

Each setup owns one {{ <icon name="tree-wcs" /> }} work coordinate system. G54 to G59 is only the label
the post writes for it. Heights that are measured from the work offset read
the setup's offset.

In the **Work zero** group, **Pick markers in viewport** accepts the box markers,
part corners and round-edge centres. A box marker takes priority when
points overlap. A click on a part corner places the origin there; a round
edge supplies its centre.

On a milling setup, the WCS page disables **Tilt about X (roll)**, **Tilt
about Y (pitch)** and the **Turn X+**, **Turn X-**, **Turn Y+** and **Turn
Y-** buttons, because milling cuts along machine Z and generation refuses a
work offset tilted off Z. A hint points to **Part alignment** on the Setup
page, which turns the part instead. **X origin**, **Y origin**, **Z
origin**, **Turn about Z (yaw)**, **Turn Z+**, **Turn Z-** and **Level** stay
live. A typed value applies when you leave its field, as one undo step. On a
lathe the tilt fields and all six turn
buttons stay live. If an existing milling work offset is already tilted,
the page warns that generation will refuse it: click **Level**, then turn
the part with Part alignment.

The setup's alignment controls can align a part from faces, axes, three
points or a cylinder wall. For a cylinder, choose **Pick wall**, select
its curved wall, choose the target axis and optional angle or flip, then
choose **Apply cylinder**. **Place origin** can use a stock box, model box
or picked vertex while retaining the WCS rotation. These changes are
undoable. MCP exposes the same cylinder and origin commands.

When an axis of the work offset is flipped, the WCS page shows the post
refusal for that flip if the post refuses it. The page says that the
program is mirrored only when the post permits the flip. With no flipped
axis, the page shows no flip note.

Face, Contour, Pocket and 2D Adaptive can generate picked features in an
aligned milling setup. **3D Pocket**, **3D Adaptive** and **3D Finish**
also work there, including area controls and picked boundaries in the
setup frame. Extra area controls on the 2D kinds, tilt combined with
picks and unverified operation kinds still receive named refusals. Keep
each pick with its intended setup; changing the alignment makes affected
paths stale.

While nobody placed the work zero, it is the model origin. The page, the
compass and the status strip then read "model origin (not placed)", and a row
of the Issues card asks for a look once the setup has an operation. **Set work
zero** opens the group; **Model origin is right** keeps it there. The row does
not hold the post.

## A setup turned by a rotary

On a mill with one rotary that turns the part, a later setup can keep the
clamping of the setup before it and state only the angle of the rotary. Use it
for a hole, a thread, a 3D pocket or a 3D finish on another side of the part:
these kinds have no tilt of their own.

1. Make the setup with **New setup with this stock and work zero**, so the two
   setups have one work zero. The work zero is on the line of the rotary.
2. Open **How the part sits**. In the row **Clamped as Setup1, A at**, type the
   angle that the control reads, then click **Turn**.
3. Make the operations of that side in this setup.

The part turns in the view to the place where the rotary holds it. The machine
file states the axis, the direction and the travel, so a B rotary or a reversed
table works the same way. The program lifts Z, turns the rotary and continues:
it does not stop, because nobody clamps the part again. The other setups of the
program state the angle 0.

**Clear angle** removes the angle and leaves the part as it is turned. The
program then stops between the setups, as for each new clamping.

CamCraft holds the program, and names the setup, when:

- the work zero, the work offset, the machine or the post of the two setups
  are no longer the same, or the work zero is off the line of the rotary;
- the angle is outside the travel of the rotary;
- a fixture of the first setup has no copy of the same shape in the turned
  setup. Add a copy of each where it stands after the turn. CamCraft does not
  check that place. A copy that is off it can be held against the stock when
  it touches the stock;
- the post does not read a setup angle. The LinuxCNC post reads it;
- the machine has more than one rotary, or the rotary tilts the tool.

An operation with a tilt of its own stays in the setup that has no angle.

### One drill for the holes on each side

A Drill, a Bore or a Thread operation can take the same holes at each other
angle of the rotary. Make the operation and detect its holes. Then click
**Drill other angles** under **Other angles** on its Geometry tab.

CamCraft finds the holes of the same diameter that the rotary can turn up. It
makes one turned setup and one line in the operation list for each angle, and
it uses a turned setup that stands. A through hole is drilled from one side.

A hole in the far wall of a cross bore starts inside the part. If its head
pocket is on the other side, it leaves the first operation and is drilled from
that side. A plain one stays in the first operation, which drills the two walls
in one pass. To drill it from the other side, take it out of the hole list and
click the button again. The status line names each such hole. After **Take out
other angles**, detect the holes again to get a moved hole back.

Each line has the tool and the settings of the first operation. Change them
there, then generate each line again. A line has only its own holes. The
program keeps the tool, lifts Z and turns the rotary between the angles.

After the part changes, click **Find other angles again**. A line that still
fits keeps its path. **Take out other angles** deletes the lines and keeps the
setups. An angle outside the travel of the rotary is named in the status line.

## Carrying stock to the next setup

**New setup with this stock and work zero**, in the setup's menu, starts the
new setup from a copy of the active setup's stock and work-offset placement;
re-place the copy to describe how the part is re-clamped.

The copy is made one time. If the first setup's stock is made larger later
and the new setup still uses its own, unedited copy, the post is held: the
message names both setups and how far the larger stock stands past the copy.
Set the stock of the new setup again, or let it take what the setup before
it leaves behind. A copy of a copy is compared with the first stock it came
from. A stock that you set yourself is not compared.

In the **Stock** group of any setup after the first, the stock source can
instead be what the setup before it leaves behind. Verification, rest
machining and the fixture checks of that setup then see the material the
earlier setup left, not the raw stock. CamCraft refuses that choice by
name when it cannot verify the carry, for example between setups on
different machines. The two setups must state the same material, also when nobody picked a source and the hold is the same: see [One piece has one material](@/guide/check-and-post/order-of-operations.md#one-piece-has-one-material).

A side-on setup can carry the earlier stock through any turn about X, Y or Z,
not only a quarter turn (90 degrees): a 30 degree trunnion tilt and a skew
turn carry as well. What stays refused, by name, is a carry between setups
on different machines, a turn that mirrors the part, a carry on a machine
that is not a mill, and a tilted turn on stock that the field engine holds.
For a side-on carry the column simulation keeps a conservative hull: it can
retain extra material, but never removes material merely because the setup
turned. Read the carry note in the verification report.

When the cut history is too large to read exactly (the columns times the
cuts pass ten million), as after a whole-model rough, a side-on setup is
carried as the column hull and not refused. The hull is never smaller than
the body and at most one cell larger on a turned face, and the cuts after
the turn go into the columns. The next setup is no longer judged against
the raw block, so its holder and shank checks do not flag uncut stock as
the part. Any other refusal of the exact read, such as non-finite
geometry, still refuses by name.

A box stock that keeps its cut history also keeps the machined walls and
cavities through a side-on turn, quarter turn or not, not only the column
heights. The carry keeps the swept-tool geometry and reads separate material intervals
along the new columns, and later cuts, stock clips and further turns keep
them. Fixture checks use those intervals, so a fixture can touch a finished
wall or sit in a cavity without a false collision. A later cut through the
part is still caught.

The verdict retains a gouge cut before the turn, even if that hull hides
it in the new view. It credits the departing setup's declared chamfers,
deburrs and marks before retaining gouges, including when the next setup
starts from a new block. A cut deeper than the declared finish remains
a gouge; a later setup cannot erase it.

## Raw stock only

A stock made from a model can be a casting or a blank that already stands
below the part where it comes in. Tick **The source model is raw stock only
(not judged as the part)** on the Stock page when the source model is that
blank and the finished part is its own model. The post's gouge check then
does not judge the source model as the part. An operation that machines the
source model judges it again. CamCraft says by name when a mark no longer
matches its model.

With the mark on, a stock that is already below the part at its incoming
heights still holds the post, as a gouge. To accept that stock for the
session, acknowledge the inherited deficits: the post then compares the
stock it receives with the stock the program leaves, on the same simulation
grid, and reports the count of the cells that stay at their incoming
heights, the worst depth and its location as a note. A new or deeper
deficit still holds the post. The acknowledgment is available through MCP:
`set_raw_stock_only` with `report_inherited_deficits`. It lasts for the
session only; opening the project clears it and keeps the mark.

The acknowledgment has a narrow scope. It reports the unchanged deficits
only for one upright setup on the column stock engine. It does not clear
them in these cases:

- the stock walk spans more than one setup;
- a planned operation uses an undercut cutter;
- the program has a torch: the torch removes material that the column
  stock never sees;
- a touch probe runs in another setup.

A wire program never reads the note. The stock simulation refuses a wire
cut in every case and names the wire laws, because the wire laws verify it.

A program of touch probes or torches alone cuts nothing, so its operations
judge no stock. The stock walk judges that program, and the post refuses it
by name when the walk cannot carry its stock across setups.

Outside that scope the full gouge check stays in force.

## A new setup

**New setup**, in the menu of a setup, adds a setup, makes it the active one,
and opens its page. It is one undo step. Answer the page from the top: pick
the **Machine** and its post, set the **Stock** and the **Work zero**, then
the **Tools** and the **Workholding**. The header of each group shows a tick
for what is set and a ring for what is not set yet, so the page says what is
still open. To start from the stock and the work zero of the active setup, use
**New setup with this stock and work zero** (see
[Carrying stock to the next setup](#carrying-stock-to-the-next-setup)).

## Machines

The machine type button at the left of the ribbon mounts a built-in machine for
Milling, Turning, Mill-turning, Plasma cutting, Wire EDM, Sinker EDM or
Laser cutting, and the ribbon shows only the operations that machine can
run. Mill-turning is a lathe with live tooling, not
turning on a mill: see [Mill-turn](@/guide/check-and-post/machines.md#mill-turn). CamCraft also ships machine files for several
Tormach mills. The **Machines** window, which opens from the Machine group of a setup, picks and edits the machine. Its **Library** page browses, validates and edits `.mch` machine files. See [Machine types](@/guide/check-and-post/machines.md) for what each kind allows.

The **Machines** window has two pages: **This setup** and **Library**. It opens on **This setup**. The Library page has a search box and the source buttons **All**, **Shipped**, **My machines**, **In project** and **Favourites**. The table below them has one group for each machine kind: Mill, Lathe, Mill-turn, Plasma, Waterjet, Laser, Wire EDM and Sinker EDM. **My machines** lists the machine files that you added. A machine file that you add (new, copy, import) gets a star, and you can take it off. **Favourites** lists the starred machines; the page opens on it when a machine has a star, else on **All**. The machine that the setup uses stays in the list under each button. A search or a source button opens each group that has a hit. The detail card shows the properties of the selected machine. **New...** in the footer lists the kinds and starts a new machine file of that kind. The footer stays visible while you scroll the table or the card.

Single-click selects a machine to inspect, and does not change the setup. The **Use for** list at the top of the page names the active setup, and the button in the footer reads **Use for <setup>** with that name. Click the button, or double-click a valid, unmounted row in the table, to assign the selected machine to the active setup in one undo step (Ctrl+Z or Cmd+Z restores the previous machine). The window can show a setup that is not the active one. Then the Library page says `<setup> is not the active setup`, and the button and the double click still write the active setup's machine. If the selected machine is already mounted, the button is off and `Cannot assign:` says so. A machine that fails validation shows `Cannot assign - fails validation`; its refusals are Issues rows.

The machine list, the holder list of the tool library window, the material
lists of the cutting rows and the source tool and holder lists of the tool
guide have a text field at the top of the open list. Typing filters the
entries (case-insensitive, any part of the name); the arrow keys move,
Enter picks and Escape closes the list and keeps the old value.

A machine file states facts such as axis travel, spindle speed range and
rigid-tapping support. CamCraft checks a program against the facts the
mounted machine states before it posts. A machine file is not a guarantee
that a real machine is safe to run: check its numbers against your
machine's manual.

## Setups on different machines

Setups can sit on different machines or posts. Each such group generates on
its own machine, and Post writes one NC file per machine and post, each
checked against its own machine.

## Setup sheets

The **Tools** group of a setup lists its tools in change order, with cut and
rapid lengths and the estimated time. **Export setup sheets…** writes one
text page per setup. Posting does not write them.

Each generated operation also shows its own estimated time: on its
Browser row ("est 2:06"), on the status band of its Properties page, and
on its line under its tool in the Tools group, with the cut and rapid time
apart (cut time includes the dwells of cycles). A stale, failed, blocked
or never-generated operation shows no time ("stale" or "-"), never 0.
Each tool row of the Tool list is the sum of its operations plus 20 s for
each load of the tool, shown as its own "tool change" line. While an
operation is stale its old path still counts in the tool row, so the
operation lines do not add up to the row until you generate it again.
Over MCP, `get_job` gives each current operation `est_s`, `est_cut_s` and
`est_rapid_s` in seconds.

Under the row of an operation with **Entry positions (pre-drilled)** on,
the sheet tells the operator to drill the entry holes first. With a
current toolpath that goes down drilled holes, it lists each entry: its
position, the lowest Z of the plunge there, the drill's diameter and the
name and tool of the Drill operation. If the path goes down no drilled hole
(for example the drill is too narrow), the sheet says so and that the
entry of the operation stands. If the toolpath is not current, the sheet
says the entry positions are not known: generate the operation. The
positions are the places where a straight feed descent of the operation
meets one of an earlier Drill operation in the same setup, within 0.001 mm.
An operation without the switch prints nothing.

For which unit and zero every number uses, see
[Units and coordinates](@/guide/reference/units-and-coordinates.md).
