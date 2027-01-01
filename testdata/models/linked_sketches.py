#!/usr/bin/env python3
"""Writes linked_sketches.sc, linked_sketches_edited.sc and linked_sketches_turned.sc
(the first one with the plane of GrooveSketch turned over).

Provenance: our own plate (hole_on_pocket_wall.sc) with five sketches added to
its records by this script, in the layout SolidCraft writes (tangency-labs/
solidcraft, crates/doc/src/model_cache.rs and crates/sketch/src/model.rs). The
body is the plate's own, untouched: 160 x 70 x 15 mm, top at Z 15, with a pocket
140 x 50 to Z 11. SolidCraft did not save these files; its own files with
sketches are hole_on_pocket_wall.sc and solidcraft_for_beginners.sc.

The edited file is the same design after: a longer spiral and a larger keep-out,
a moved first groove, a deleted second groove, and PocketSketch renamed.
"""
import copy, hashlib, json, math, pathlib, zipfile

HERE = pathlib.Path(__file__).parent
DONE = {"continuations": 0, "curve_determined": [], "dof": 0, "failing": [], "folded": [],
        "iterations": 0, "max_residual": 0.0, "oversized": None, "point_determined": [],
        "redundant": [], "status": "solved"}


def sketch(points, curves):
    return {"points": [{"id": "origin", "pos": [0.0, 0.0], "fixed": True}]
            + [{"id": f"p{i + 1}", "pos": list(p), "fixed": False} for i, p in enumerate(points)],
            "curves": curves, "constraints": [], "counters": {}}


def line(name, a, b, **more):
    return {"id": name, "type": "line", "a": a, "b": b, "construction": False, **more}


def added(edited, turned=False):
    turns, n = (2.5 if edited else 2.0), 41
    spiral = []
    for i in range(n):
        t = i / (n - 1) * turns * 2 * math.pi
        r = 4.0 + t / (2 * math.pi) * 5.0
        spiral.append([-40.0 + r * math.cos(t), r * math.sin(t)])
    flat = {"x_dir": [1.0, 0.0, 0.0], "y_dir": [0.0, 1.0, 0.0]}
    groove = 2.0 if edited else 0.0
    grooves = [line("l1", 1, 2)] + ([] if edited else [line("l2", 3, 4)])
    return [
        (101, "SpiralSketch", {"origin": [0.0, 0.0, 11.0], **flat},
         sketch(spiral + [[10.0, 0.0]],
                [{"id": "s1", "type": "spline", "pts": list(range(1, n + 1)), "construction": False},
                 {"id": "c1", "type": "circle", "c": n + 1, "r": 9.0 if edited else 8.0,
                  "construction": False},
                 line("l9", 1, n + 1, construction=True)])),
        (102, "GrooveSketch", {"origin": [0.0, 0.0, 15.0], "x_dir": flat["x_dir"],
                               "y_dir": [0.0, -1.0 if turned else 1.0, 0.0]},
         sketch([[-60.0, 30.0 + groove], [60.0, 30.0 + groove], [-60.0, -30.0], [60.0, -30.0]],
                grooves)),
        # On the underside, drawn as seen from below: y runs to -Y.
        (103, "UndersideSketch", {"origin": [0.0, 0.0, 0.0], "x_dir": [1.0, 0.0, 0.0],
                                  "y_dir": [0.0, -1.0, 0.0]},
         sketch([[10.0, 5.0], [40.0, 5.0], [40.0, 20.0], [20.0, 20.0], [10.0, 10.0],
                 [20.0, 10.0]],
                [line("l1", 1, 2), line("l2", 2, 3), line("l3", 3, 4),
                 {"id": "a1", "type": "arc", "c": 6, "a": 4, "b": 5, "construction": False},
                 line("l4", 5, 1)])),
        (104, "SideSketch", {"origin": [80.0, 0.0, 7.0], "x_dir": [0.0, 1.0, 0.0],
                             "y_dir": [0.0, 0.0, 1.0]},
         sketch([[0.0, 0.0]], [{"id": "c1", "type": "circle", "c": 1, "r": 3.0,
                                "construction": False}])),
        (105, "ShapesSketch", {"origin": [0.0, 0.0, 15.0], **flat},
         sketch([[0.0, 0.0], [10.0, 0.0], [20.0, 0.0], [25.0, 8.0], [30.0, 0.0]],
                [{"id": "e1", "type": "ellipse", "c": 1, "m": 2, "r": 4.0, "construction": False},
                 {"id": "q1", "type": "conic", "a": 3, "apex": 4, "b": 5, "rho": 0.5,
                  "construction": False}])),
    ]


def write(name, edited, turned=False):
    with zipfile.ZipFile(HERE / "hole_on_pocket_wall.sc") as z:
        parts = {n: z.read(n) for n in z.namelist()}
    doc, man = json.loads(parts["document.json"]), json.loads(parts["cache/model.json"])
    model = man["model"]
    last = model["features"][-1]["state"]
    for feature, title, plane, drawn in added(edited, turned):
        doc["features"].append({"id": feature, "name": title, "type": "sketch", "sketch": drawn,
                                "plane": {"name": "XY", "type": "origin"}, "suppressed": False})
        model["sketches"].append({"feature": feature, "name": title, "plane": plane,
                                  "sketch": drawn, "report": copy.deepcopy(DONE)})
        state = copy.deepcopy(model["states"][last])
        state["sketches"] = [[0, len(model["sketches"])]]
        model["states"].append(state)
        last = len(model["states"]) - 1
        model["features"].append({"id": feature, "fingerprint": f"{feature:016x}", "ms": 0.0,
                                  "skipped": False, "state": last})
    if edited:
        for row in doc["features"] + model["sketches"]:
            if row.get("name") == "PocketSketch":
                row["name"] = "PocketOutline"
    parts["document.json"] = json.dumps(doc).encode()
    man["document"] = hashlib.sha256(parts["document.json"]).hexdigest()
    parts["cache/model.json"] = json.dumps(man).encode()
    with zipfile.ZipFile(HERE / name, "w", zipfile.ZIP_DEFLATED) as z:
        for entry, data in parts.items():
            info = zipfile.ZipInfo(entry, (2027, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, data)


write("linked_sketches.sc", False)
write("linked_sketches_edited.sc", True)
write("linked_sketches_turned.sc", False, turned=True)
