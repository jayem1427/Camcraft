//! Which operations read a picked selection on a tilted (3+2) plane.
//!
//! The pick walk projects each pick through the plane's frame
//! (`TiltedFrame::to_local`), the one door that `run_job` reads the
//! material through. So a pick lies exactly where the cut runs. A kind is
//! in the list only when each read of its picks goes through that frame.
//! DXF sketch picks are not in the list: they are read as plan XY.
//!
//! Provenance: our own selection law; no vendor material consulted.

use super::*;

/// The refusal of a pick that the plane cannot read: generation, the
/// preview and the pick door say the same words (#5640).
pub(super) const TILTED_SELECTION: &str = "a tilted plane cannot yet index a picked selection - pick a whole model instead";

/// Whether a 3+2 index of `params` reads the picks `items` on its plane.
fn on_plane(params: &OpParams, items: &[GeoSel]) -> bool {
    matches!(
        params,
        OpParams::Face { .. }
            | OpParams::Contour { .. }
            | OpParams::Pocket { .. }
            | OpParams::Adaptive2D { .. }
            | OpParams::Offset2D { .. }
            | OpParams::Slot { .. }
            | OpParams::Chamfer2D { .. }
            | OpParams::Circular { .. }
            | OpParams::Engrave { .. }
            | OpParams::VCarve { .. }
            | OpParams::Trace { edge: None, .. }
    ) && !items.iter().any(|g| matches!(g.feature, FeatureSel::SketchChain(_) | FeatureSel::SketchLayer(_)))
}

/// Refuse a picked source that the tilted plane of `params` cannot read.
/// An operation without a tilt, and each other source, pass.
///
/// # Errors
/// [`TILTED_SELECTION`].
pub(super) fn check(params: &OpParams, src: &SrcRef) -> Result<(), GenError> {
    match src {
        SrcRef::Selection(items) if params.tilt().is_some() && !on_plane(params, items) => Err(GenError::Invalid(TILTED_SELECTION.into())),
        _ => Ok(()),
    }
}

/// The plane that the picks of `params` are read on: `None` is setup XY.
///
/// # Errors
/// A tilt that states no direction.
pub(super) fn plane(params: &OpParams) -> Result<Option<crate::cl::TiltedFrame>, GenError> {
    OpFrame::new(None, params.tilt()).checked_frame()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operation::{OpType, seed_params};

    fn refused(kind: OpType, feature: FeatureSel, tilted: bool) -> bool {
        let mut p = seed_params(kind.ordinal());
        if tilted && let Some(slot) = p.tilt_slot() {
            *slot = Some(Tilt { basis_version: 1, a_deg: 90.0, b_deg: 0.0, origin: [0.0; 3] });
        }
        check(&p, &SrcRef::Selection(vec![GeoSel { entity: "part".into(), feature }])).is_err()
    }

    /// A model pick is read on the plane. A DXF sketch pick is plan XY, so
    /// it is refused there, never cut as its plan outline.
    #[test]
    fn a_sketch_pick_is_refused_only_under_a_tilt() {
        for kind in [OpType::Contour, OpType::Pocket, OpType::Slot, OpType::Chamfer2D] {
            assert!(refused(kind, FeatureSel::SketchChain(crate::geometry::sketch_chains::ChainId(1)), true), "{kind:?}");
            assert!(!refused(kind, FeatureSel::SketchChain(crate::geometry::sketch_chains::ChainId(1)), false), "{kind:?} upright");
            assert!(!refused(kind, FeatureSel::Face(1), true), "{kind:?} on a face");
        }
    }

    /// An edge-following Trace rides 3D edges in the setup's own frame.
    #[test]
    fn an_edge_following_trace_is_refused_under_a_tilt() {
        let mut p = seed_params(OpType::Trace.ordinal());
        let src = SrcRef::Selection(vec![GeoSel { entity: "part".into(), feature: FeatureSel::Chain(1) }]);
        if let OpParams::Trace { tilt, .. } = &mut p {
            *tilt = Some(Tilt { basis_version: 1, a_deg: 90.0, b_deg: 0.0, origin: [0.0; 3] });
        }
        assert!(check(&p, &src).is_ok());
        if let OpParams::Trace { edge, .. } = &mut p {
            *edge = Some(crate::operation::EdgeFollow::default());
        }
        assert!(check(&p, &src).is_err());
    }
}
