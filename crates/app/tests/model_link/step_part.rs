//! A stepped plate written as a STEP file, by its dimensions: the "same part,
//! next revision" fixture of `step_revision`. Each revision is a whole new
//! file, as a CAD export is, and `Export` also renumbers the entities and
//! lists the faces in the other order, as a second export can.
//! Provenance: our own geometry, written as ISO 10303-21 entities from the
//! public ISO 10303-42 definitions. No user file and no vendor output.

use std::collections::HashMap;
use std::fmt::Write as _;

/// A plate of `length` x `width`. Its floor is at z 0. The part left of
/// `step` is `ledge` high, the rest is `height` high. Each hole is
/// (x, y, diameter), through the high part.
#[derive(Clone, Debug, PartialEq)]
pub struct Plate {
    pub length: f64,
    pub width: f64,
    pub step: f64,
    pub ledge: f64,
    pub height: f64,
    pub holes: Vec<(f64, f64, f64)>,
    /// Where the corner at the origin lies: a part whose CAD origin moved.
    pub origin: [f64; 3],
}

impl Plate {
    pub fn base() -> Self {
        Plate { length: 60.0, width: 40.0, step: 20.0, ledge: 6.0, height: 12.0, holes: vec![(42.0, 20.0, 10.0)], origin: [0.0; 3] }
    }
}

/// How the file is written; the shape is the same.
#[derive(Clone, Copy, Debug, Default)]
pub struct Export {
    pub first_id: usize,
    pub reversed: bool,
}

struct Step {
    out: String,
    next: usize,
    /// A vertex by its coordinates, and a straight edge by its two vertices.
    verts: HashMap<[u64; 3], (usize, [f64; 3])>,
    edges: HashMap<(usize, usize), usize>,
}

impl Step {
    fn add(&mut self, body: &str) -> usize {
        let id = self.next;
        self.next += 1;
        writeln!(self.out, "#{id}={body};").expect("a string takes a line");
        id
    }

    fn point(&mut self, p: [f64; 3]) -> usize {
        self.add(&format!("CARTESIAN_POINT('',({:.6},{:.6},{:.6}))", p[0], p[1], p[2]))
    }

    fn direction(&mut self, d: [f64; 3]) -> usize {
        self.add(&format!("DIRECTION('',({:.6},{:.6},{:.6}))", d[0], d[1], d[2]))
    }

    fn vertex(&mut self, p: [f64; 3]) -> usize {
        let key = p.map(|v| (v + 0.0).to_bits());
        if let Some((id, _)) = self.verts.get(&key) {
            return *id;
        }
        let at = self.point(p);
        let id = self.add(&format!("VERTEX_POINT('',#{at})"));
        self.verts.insert(key, (id, p));
        id
    }

    /// The oriented edge from `a` to `b`, over the one edge the two share.
    fn line(&mut self, a: [f64; 3], b: [f64; 3]) -> usize {
        let (va, vb) = (self.vertex(a), self.vertex(b));
        if let Some(edge) = self.edges.get(&(vb, va)).copied() {
            return self.add(&format!("ORIENTED_EDGE('',*,*,#{edge},.F.)"));
        }
        let edge = match self.edges.get(&(va, vb)).copied() {
            Some(edge) => edge,
            None => {
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let (p, dir) = (self.point(a), self.direction(d.map(|v| v / len)));
                let vector = self.add(&format!("VECTOR('',#{dir},1.)"));
                let line = self.add(&format!("LINE('',#{p},#{vector})"));
                let edge = self.add(&format!("EDGE_CURVE('',#{va},#{vb},#{line},.T.)"));
                self.edges.insert((va, vb), edge);
                edge
            }
        };
        self.add(&format!("ORIENTED_EDGE('',*,*,#{edge},.T.)"))
    }

    fn placement(&mut self, at: [f64; 3], z: [f64; 3], x: [f64; 3]) -> usize {
        let (p, z, x) = (self.point(at), self.direction(z), self.direction(x));
        self.add(&format!("AXIS2_PLACEMENT_3D('',#{p},#{z},#{x})"))
    }

    fn circle(&mut self, c: [f64; 3], r: f64) -> usize {
        let v = self.vertex([c[0] + r, c[1], c[2]]);
        let frame = self.placement(c, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let circle = self.add(&format!("CIRCLE('',#{frame},{r:.6})"));
        self.add(&format!("EDGE_CURVE('',#{v},#{v},#{circle},.T.)"))
    }

    fn bound(&mut self, kind: &str, edges: &[usize]) -> usize {
        let list = edges.iter().map(|e| format!("#{e}")).collect::<Vec<_>>().join(",");
        let ring = self.add(&format!("EDGE_LOOP('',({list}))"));
        self.add(&format!("{kind}('',#{ring},.T.)"))
    }

    /// A flat face: `outer` runs counterclockwise about `normal`; each of
    /// `rims` is a circle edge and its sense.
    fn flat(&mut self, outer: &[[f64; 3]], normal: [f64; 3], rims: &[(usize, bool)]) -> usize {
        let edges: Vec<usize> = (0..outer.len()).map(|i| self.line(outer[i], outer[(i + 1) % outer.len()])).collect();
        let mut bounds = vec![self.bound("FACE_OUTER_BOUND", &edges)];
        for &(rim, forward) in rims {
            let sense = if forward { ".T." } else { ".F." };
            let edge = self.add(&format!("ORIENTED_EDGE('',*,*,#{rim},{sense})"));
            bounds.push(self.bound("FACE_BOUND", &[edge]));
        }
        let x = if normal[0].abs() > 0.5 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let frame = self.placement(outer[0], normal, x);
        let plane = self.add(&format!("PLANE('',#{frame})"));
        let list = bounds.iter().map(|b| format!("#{b}")).collect::<Vec<_>>().join(",");
        self.add(&format!("ADVANCED_FACE('',({list}),#{plane},.T.)"))
    }
}

/// The plate as the text of a STEP file.
pub fn step_text(plate: &Plate, export: Export) -> String {
    let mut s = Step { out: String::new(), next: export.first_id.max(1), verts: HashMap::new(), edges: HashMap::new() };
    let o = plate.origin;
    let p = |x: f64, y: f64, z: f64| [x + o[0], y + o[1], z + o[2]];
    let (l, w, st, lo, hi) = (plate.length, plate.width, plate.step, plate.ledge, plate.height);

    let mut walls = Vec::new();
    let (mut floor_rims, mut top_rims) = (Vec::new(), Vec::new());
    for &(x, y, d) in &plate.holes {
        let r = d / 2.0;
        let (low, high) = (s.circle(p(x, y, 0.0), r), s.circle(p(x, y, hi), r));
        floor_rims.push((low, true));
        top_rims.push((high, false));
        let up = s.line(p(x + r, y, 0.0), p(x + r, y, hi));
        let down = s.line(p(x + r, y, hi), p(x + r, y, 0.0));
        let a = s.add(&format!("ORIENTED_EDGE('',*,*,#{low},.F.)"));
        let b = s.add(&format!("ORIENTED_EDGE('',*,*,#{high},.T.)"));
        let ring = s.bound("FACE_OUTER_BOUND", &[a, up, b, down]);
        let frame = s.placement(p(x, y, 0.0), [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let cylinder = s.add(&format!("CYLINDRICAL_SURFACE('',#{frame},{r:.6})"));
        walls.push(s.add(&format!("ADVANCED_FACE('',(#{ring}),#{cylinder},.F.)")));
    }
    let mut faces = vec![
        s.flat(&[p(0.0, 0.0, 0.0), p(0.0, w, 0.0), p(l, w, 0.0), p(l, 0.0, 0.0)], [0.0, 0.0, -1.0], &floor_rims),
        s.flat(&[p(st, 0.0, hi), p(l, 0.0, hi), p(l, w, hi), p(st, w, hi)], [0.0, 0.0, 1.0], &top_rims),
        s.flat(&[p(0.0, 0.0, lo), p(st, 0.0, lo), p(st, w, lo), p(0.0, w, lo)], [0.0, 0.0, 1.0], &[]),
        s.flat(&[p(0.0, 0.0, 0.0), p(0.0, 0.0, lo), p(0.0, w, lo), p(0.0, w, 0.0)], [-1.0, 0.0, 0.0], &[]),
        s.flat(&[p(st, 0.0, lo), p(st, 0.0, hi), p(st, w, hi), p(st, w, lo)], [-1.0, 0.0, 0.0], &[]),
        s.flat(&[p(l, 0.0, 0.0), p(l, w, 0.0), p(l, w, hi), p(l, 0.0, hi)], [1.0, 0.0, 0.0], &[]),
        s.flat(&[p(0.0, 0.0, 0.0), p(l, 0.0, 0.0), p(l, 0.0, hi), p(st, 0.0, hi), p(st, 0.0, lo), p(0.0, 0.0, lo)], [0.0, -1.0, 0.0], &[]),
        s.flat(&[p(0.0, w, 0.0), p(0.0, w, lo), p(st, w, lo), p(st, w, hi), p(l, w, hi), p(l, w, 0.0)], [0.0, 1.0, 0.0], &[]),
    ];
    faces.extend(walls);
    if export.reversed {
        faces.reverse();
    }

    let list = faces.iter().map(|f| format!("#{f}")).collect::<Vec<_>>().join(",");
    let shell = s.add(&format!("CLOSED_SHELL('',({list}))"));
    let solid = s.add(&format!("MANIFOLD_SOLID_BREP('',#{shell})"));
    let frame = s.placement([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let mm = s.add("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))");
    let rad = s.add("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))");
    let sr = s.add("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())");
    let tol = s.add(&format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-6),#{mm},'distance_accuracy_value','')"));
    let context = s.add(&format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{tol})) GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr})) REPRESENTATION_CONTEXT('',''))"
    ));
    let shape = s.add(&format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{frame},#{solid}),#{context})"));
    let app = s.add("APPLICATION_CONTEXT('automotive design')");
    let product_context = s.add(&format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let product = s.add(&format!("PRODUCT('plate','plate','',(#{product_context}))"));
    let formation = s.add(&format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
    let design = s.add(&format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"));
    let definition = s.add(&format!("PRODUCT_DEFINITION('design','',#{formation},#{design})"));
    let of_shape = s.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
    s.add(&format!("SHAPE_DEFINITION_REPRESENTATION(#{of_shape},#{shape})"));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('plate','',(''),(''),'','','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        s.out
    )
}
