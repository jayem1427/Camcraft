//! The traced stock seen from another setup than the one its field was cut
//! in. The playback cuts the whole program into one field, in the frame of
//! the setup it starts on; while an operation of a turned setup plays, the
//! view shows the part as that setup holds it. Nothing is cut again: the
//! camera, the projection and the work turn are carried into the field's
//! frame, so the picture and its depth are the turned stock's.
//! Provenance: our own rigid-motion math; no vendor material consulted.

use camcraft_app::geometry::{quat_conjugate, quat_rotate_point, transform_inverse_point, transform_point, Point3};
use camcraft_app::schema::Location;
use camcraft_app::stock_sim::preview::LIGHT;
use camcraft_app::stock_sim::PreviewCamera;

use super::{preview_camera, StockEye, Turn};
use crate::viewport::Camera;

/// The eye's camera, projection and work turn.
type Carried = (PreviewCamera, [[f32; 4]; 4], Option<Turn>);

impl StockEye {
    /// Where the scene holds the field's frame (`None`: the same frame).
    /// Said before each `prepare`. A picture of another place is dropped.
    pub fn place(&mut self, placed: Option<Location>) {
        if self.placed != placed {
            self.placed = placed;
            self.frame = None;
            self.refused = None;
        }
    }

    /// The camera, the projection and the turn, in the field's frame.
    pub(super) fn carried(
        &self,
        cam: &Camera,
        mvp: &[[f32; 4]; 4],
        turn: Option<Turn>,
    ) -> Result<Carried, String> {
        let pcam = preview_camera(cam).ok_or("the camera basis is degenerate")?;
        Ok(match self.placed {
            None => (pcam, *mvp, turn),
            Some(l) => (camera_into(l, pcam), projection_of(mvp, l), turn.map(|t| turn_into(l, t))),
        })
    }

    /// The lamp's direction in the field's frame: it stands still over the
    /// scene, so the top of a turned part is lit and not its old top.
    pub(super) fn light(&self) -> Point3 {
        self.placed.map_or(LIGHT, |l| direction_into(l, LIGHT))
    }
}

fn direction_into(l: Location, d: Point3) -> Point3 {
    quat_rotate_point(quat_conjugate(l.rot), d)
}

fn camera_into(l: Location, c: PreviewCamera) -> PreviewCamera {
    PreviewCamera {
        eye: transform_inverse_point(c.eye, l.pos, l.rot),
        fwd: direction_into(l, c.fwd),
        right: direction_into(l, c.right),
        up: direction_into(l, c.up),
        ..c
    }
}

fn turn_into(l: Location, t: Turn) -> Turn {
    let p = |a: [f64; 3]| Point3::new(a[0], a[1], a[2]);
    let (o, d) = (transform_inverse_point(p(t.origin), l.pos, l.rot), direction_into(l, p(t.dir)));
    Turn { origin: [o.x, o.y, o.z], dir: [d.x, d.y, d.z], ..t }
}

/// `mvp * l`, column-major: it projects a point of the field's frame.
fn projection_of(mvp: &[[f32; 4]; 4], l: Location) -> [[f32; 4]; 4] {
    let o = transform_point(Point3::ZERO, l.pos, l.rot);
    let axis = |x, y, z| {
        let v = quat_rotate_point(l.rot, Point3::new(x, y, z));
        [v.x, v.y, v.z, 0.0]
    };
    let cols = [axis(1.0, 0.0, 0.0), axis(0.0, 1.0, 0.0), axis(0.0, 0.0, 1.0), [o.x, o.y, o.z, 1.0]];
    cols.map(|c| std::array::from_fn(|row| (0..4).map(|k| f64::from(mvp[k][row]) * c[k]).sum::<f64>() as f32))
}

#[cfg(test)]
#[path = "placed_tests.rs"]
mod tests;
