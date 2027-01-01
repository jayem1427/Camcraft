# Parity row A10: fix map for the bad programs that pass Verify and post

Written 2027-01-01. All five upstream issues are open. Each one was reproduced by
`crates/app/tests/parity_a10` on two trees:

- this fork's `main`, `2b42372b5` (933 commits behind upstream)
- upstream `NeoTech/Camcraft` `main`, `b3cf0290f`

The tests gave the same result on both. Nothing on upstream `main` repairs any of the five yet.

**Since then, this branch** holds upstream `main` `88b5b9f79` and the repairs of #7377 and #10286.
Their repros are in the normal run. Nothing was sent upstream.

## Run it

```
cargo test -p camcraft-app --test parity_a10                 # controls and repaired: 16 pass
cargo test -p camcraft-app --test parity_a10 -- --ignored    # repros: 7 fail until repaired
```

The first build takes some minutes, the tests about 15 seconds. Each repro states the correct
behaviour. When an issue is repaired, its repro goes green: then take its `#[ignore]` off.

## The map

"Trial" is a small repair that was put on upstream `main` to see if the map is right. The repros of
that issue went green with it and the controls stayed green. The trials are not merged and not reviewed.
With all of them in, on top of #10270 and #10274, 15 of the 17 tests pass (the two that stay red are
right jobs that are refused, see below), and so do the 1237 library tests of `camcraft-sim`. The
other app tests were not run with the trials. Some will need the new holds of #7377 pinned.

| Issue | What posts | Where | Repair | State |
|---|---|---|---|---|
| #7377 | A 62.8 mm slot at full width from an Adaptive that asks for 20 % load | `Warning::blocks_post`, `crates/sim/src/verify/warning.rs` | The Adaptive cause of `StrategyFallback` holds the post | Upstream PR #7386 did this and was closed, not merged. **Repaired here**, ported from it |
| #10286 | A strap that stands in a block turned 30 degrees | `carried_fixture_verdicts_with`, `crates/app/src/fixture_carried/gate.rs`, the `else { continue }` after the stock is read | Where the stock cannot be carried, name each fixture as not judged, and hold | Claimed upstream on 2026-12-31, work held back there. **Repaired here**, in `fixture_carried/turned.rs` |
| #10239 | A thread mill's break-through into a slow cone under the exit | `crates/sim/src/verify/thread_opening.rs` | Read the wall as one profile, and end the grant at an edge | Upstream PR #10270, open. Green with it |
| #10288 | A thread mill in a cone that the mesh draws in one ring | `ThreadBore::at_top` and `at_exit`, `crates/sim/src/verify/thread_bore.rs` | Do not excuse a face that is steep and taller than the thread is deep | **PR #10270 does not repair it.** Trial: six lines on top of #10270 |
| #10273 | A rapid through a 0.02 or 0.04 mm skin that a turned setup left | `Body::tilted_and_exact`, `crates/sim/src/stock_sim/carry_tilt.rs`, and `carry_read` in `carry_cover.rs` | Keep the turned record of the cuts for the search of thin metal alone | No upstream PR. Trial: about 20 lines. The 0.02 mm rows also need PR #10274, which is open |

## What each repair still needs

**#7377.** Done here. A 2D or 3D Adaptive that falls back stops posting. That is a change for the
user: a pocket round an island falls back today. The way out is a Pocket operation with a feed for a
full-width cut. Load control on the rings would let these areas post again, and it is a much larger
job. Upstream closed PR #7386 on an order of its maintainer (issue #4895): the old planner gets no
repair, and the new engine is to replace it. So this repair stays in the fork unless that order changes.

**#10286.** Done here. A fixture is judged against the uncut block: clear of it posts, in it holds
with a line that names two ways out, and tests press both. What the cuts leave in a turned block is
still not simulated. Upstream has a claim with held work, so expect a conflict when it lands.

**#10288.** The limit in the trial (27 degrees from the axis) is the one that #10270 uses for a
mouth over the declared entry. One right job stays refused with all the trials in: a 45 degree
chamfer that the mesh draws in four rings (`a_four_ring_chamfer_over_the_entry_posts`).

**#10273.** Keeping only the lines of thin metal is not enough. The turned setup has no record of its
own cuts, so there is nothing to find a line in when the next turn comes. A stored path needs a stamp
salt, so that it reads Stale one time. The time cost on a long program was not measured.

## Order

1. Bring the fork up to upstream `main`. The repair of #10273 builds on #9887, which the fork
   does not have, and PRs #10270 and #10274 are cut from upstream.
2. #7377 and #10286. Done on this branch.
3. #10270 when it merges, then #10288 on top of it.
4. #10274 when it merges, then #10273.

## Also seen

`the_same_hops_with_no_skin_and_no_turn_between_post` is a right job that is refused on both trees,
and with the trials in: two setups that stand turned by the same small angle, and a hop over metal that is gone. It
is safe, and it blocks a good program. No upstream issue was found or filed for it.

## Not covered

- Whole `.ngc` files were not compared. The repros read the gate and the unwritten post.
- The T pocket of #7377 was not used. It falls back only where its star cell is not found, so
  the repro is a pocket round an island.
- The cone of 4 degrees over the entry (#10288) is held here, with a 6 mm mill. The issue says that it posts.
