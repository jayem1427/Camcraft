//! The tools of a sketch: their names, keys and tips.
//! Provenance: see the crate root.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Line,
    Rectangle,
    CentreRectangle,
    Circle,
    Arc,
    CentreArc,
    Slot,
    Dimension,
    Trim,
    Offset,
    Fillet,
    PartEdge,
}

impl Tool {
    pub const ALL: [Tool; 13] = [
        Tool::Select,
        Tool::Line,
        Tool::Rectangle,
        Tool::CentreRectangle,
        Tool::Circle,
        Tool::Arc,
        Tool::CentreArc,
        Tool::Slot,
        Tool::Dimension,
        Tool::Trim,
        Tool::Offset,
        Tool::Fillet,
        Tool::PartEdge,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Line => "Line",
            Tool::Rectangle => "Rectangle",
            Tool::CentreRectangle => "Centre rectangle",
            Tool::Circle => "Circle",
            Tool::Arc => "Arc",
            Tool::CentreArc => "Centre arc",
            Tool::Slot => "Slot",
            Tool::Dimension => "Dimension",
            Tool::Trim => "Trim",
            Tool::Offset => "Offset",
            Tool::Fillet => "Fillet",
            Tool::PartEdge => "Part edge",
        }
    }

    /// The letter that takes the tool.
    #[must_use]
    pub fn key(self) -> Option<char> {
        Some(match self {
            Tool::Select => 'S',
            Tool::Line => 'L',
            Tool::Rectangle => 'R',
            Tool::Circle => 'C',
            Tool::Arc => 'A',
            Tool::Dimension => 'D',
            Tool::Trim => 'T',
            Tool::Offset => 'O',
            Tool::Fillet => 'F',
            Tool::PartEdge => 'P',
            Tool::CentreRectangle | Tool::CentreArc | Tool::Slot => return None,
        })
    }

    /// What the tool does, in a line.
    #[must_use]
    pub fn about(self) -> &'static str {
        match self {
            Tool::Select => "Pick lines, points and sizes, or drag them",
            Tool::Line => "Draw lines end to end",
            Tool::Rectangle => "Draw a rectangle from corner to corner",
            Tool::CentreRectangle => "Draw a rectangle from its centre",
            Tool::Circle => "Draw a circle from its centre",
            Tool::Arc => "Draw an arc from its two ends and a point on it",
            Tool::CentreArc => "Draw an arc from its centre and its two ends",
            Tool::Slot => "Draw a slot from the centres of its two round ends",
            Tool::Dimension => "Set the size of a line or circle, or a distance or angle between two things",
            Tool::Trim => "Cut a curve off at its nearest crossings",
            Tool::Offset => "Draw a copy of connected curves at a distance from them",
            Tool::Fillet => "Round a corner",
            Tool::PartEdge => "Copy an edge of the part into the sketch",
        }
    }
}
