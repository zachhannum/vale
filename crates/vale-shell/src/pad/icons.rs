//! The icons of the iPad layout. An icon is a stroke path in a box of 24 units.

use eframe::egui::{self, Color32, Pos2, Rect, pos2};

use super::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Raise,
    Lower,
    Smooth,
    Flatten,
    /// A drop of paint.
    Paint,
    /// A profile of flat steps with steep sides.
    Terrace,
    /// A hill with a convex slope and a concave slope.
    Shape,
    Carve,
    Ridge,
    Deposit,
    Erode,
    Weather,
    Uplift,
    Warp,
    Push,
    Noise,
    OceanRidge,
    Range,
    /// Two layers of rock in waves, one above the other.
    Folds,
    Basin,
    Seamounts,
    AbyssalHills,
    /// The profile of a continental margin: the shelf, the slope, and the
    /// rise, under the sea.
    Margin,
    /// A row of volcanoes that shrink away from the hotspot.
    Hotspot,
    /// Three islands of different sizes in a row, above the sea surface.
    IslandChain,
    /// A flat-topped plateau with stepped sides, under the sea.
    Plateau,
    /// The profile of a trench under the sea: the floor, the deep axis, and
    /// the inner wall up to the overriding plate.
    Trench,
    /// Ground that steps down across two faults, with an arrow down on the
    /// right.
    Scarp,
    /// A group of three peaks, the middle one the highest, with a cap of
    /// snow.
    Mountains,
    /// One island with a peak above the sea.
    Island,
    /// A low range under an arrow that points down.
    Compress,
    /// Tilted layers of rock under two ridges with one steep side.
    Tilt,
    /// A continent seen from above, with waves beside it.
    Continent,
    /// A ragged coast seen from above, with a long inlet into the land and
    /// two small islands off the coast.
    Coastline,
    /// A hill above a line of water: the Land section of the Terrain
    /// modes.
    Land,
    /// A drop of water: the Erosion section of the Terrain modes.
    Erosion,
    /// A line of water above the profile of a floor: the Sea floor section
    /// of the Terrain modes.
    SeaFloor,
    More,
    Move,
    /// An open hand, for the Pan tool.
    Hand,
    Undo,
    Redo,
    Layers,
    /// A folded map.
    Map,
    Toolbox,
    /// A sheet with the lines of a form.
    Attributes,
    Trash,
    Brush,
    Close,
    Back,
    Down,
    Up,
    Open,
    Tick,
    Eye,
    EyeOff,
    Raster,
    Point,
    Line,
    Polygon,
    /// A painted band, for the Polygon brush.
    PolygonBrush,
    Plus,
    /// A text cursor.
    TextCursor,
    Center,
    Reset,
    World,
    Grid,
    Delete,
    Magnet,
    /// The layout grid of the pages.
    LayoutGrid,
    Select,
    /// A rectangle with a square handle at each corner.
    Frame,
    Reshape,
    /// A polygon with a plus sign.
    PolygonAdd,
    /// A polygon with a minus sign.
    PolygonSubtract,
    /// A meandering line from a small dot, its source.
    River,
    Measure,
    /// Bent layers below the ground.
    Section,
    /// A square with a line across it.
    Split,
    Subtract,
    /// The one outline of two squares that overlap.
    Merge,
    /// A line with square handles at its vertices.
    Vertex,
    /// Two squares with one side in common and a handle on it.
    Shared,
    /// The handle of a row that a drag moves.
    Grip,
    /// A pipette.
    Eyedropper,
    /// A push pin.
    Pin,
    /// A small push pin in the circular arrow of `Reset`.
    ResetPins,
    /// A window with a header and a column at the left.
    Panels,
    /// A window with a column at the right.
    Dock,
    /// Two sheets, one behind the other.
    Pages,
    /// A price tag.
    Tag,
    /// An ellipse with a graticule.
    Projection,
    /// An open book.
    Book,
    /// A folder.
    Folder,
    /// The Properties panel: three sliders.
    Properties,
    /// Two swatches with a line of text each.
    Legend,
    /// A bar with a tick at each end.
    ScaleBar,
    /// An arrow that points up.
    NorthArrow,
    /// A bar of colors with a scale below it.
    ColorKey,
    /// A box with an arrow that points up out of it.
    Share,
    /// A mountain profile on a base line, for Polygonize.
    Polygonize,
    /// Three waves, for Contour lines.
    Contours,
    /// A line that bends down to an arrowhead at its lower end.
    Orient,
    /// A smooth wave, for the Smooth operation of lines.
    SmoothLine,
    /// Three stacked bars, for the collections of the Layers panel.
    Collections,
    /// A zigzag with a dot at each vertex.
    Simplify,
    /// A square with dashes where its parts met.
    Dissolve,
    /// A band that cuts a circle.
    Clip,
    /// A padlock, for a value that does not move.
    Lock,
    /// A vertical arrow with a head at each end.
    UpDown,
    /// Scissors.
    Cut,
    /// Two sheets that overlap.
    Copy,
    /// A clipboard.
    Paste,
    /// A magnifying glass.
    Search,
    /// Three lines that get shorter.
    Sort,
    Pause,
    /// A triangle with an exclamation mark.
    Warning,
    Laptop,
    Cloud,
    /// Four squares in a grid.
    Squares,
    /// A mountain profile on a base line.
    Terrain,
    /// A disc with long and short rays.
    Star,
    /// A tilted ellipse with a planet on it and the star at its center.
    Orbit,
    /// A sphere, its tilted axis, and a turn arrow.
    Rotation,
    /// Three wavy lines.
    Air,
    /// A planet and a small moon.
    Moons,
    /// A fan of three cards.
    Presets,
    /// A filled triangle that points right.
    Play,
    /// A circular arrow.
    Restart,
    /// A line with one sharp peak and one sharp trough.
    Run,
}

impl Icon {
    /// The path, in the syntax of an SVG path without arcs.
    fn path(self) -> &'static str {
        match self {
            Icon::Raise => "M3 18c4 0 5-11 9-11s5 11 9 11",
            Icon::Lower => "M3 7c4 0 5 11 9 11s5-11 9-11",
            Icon::Smooth => "M3 12c3-4 6-4 9 0s6 4 9 0",
            Icon::Flatten => "M4 12h16",
            Icon::Paint => "M12 3C9 8 6 11 6 15c0 3.3 2.7 6 6 6s6-2.7 6-6c0-4-3-7-6-12z",
            Icon::Terrace => "M2 19h5l1.5-5h5l1.5-5h7",
            Icon::Shape => "M3 19C3 11 6 6 12 6c1 7 4 13 9 13",
            Icon::Carve => "M3 7c4 0 5 9 9 9s5-9 9-9M12 16v5",
            Icon::Ridge => "M3 9c2 0 3 8 5 8l4-11 4 11c2 0 3-8 5-8",
            Icon::Deposit => "M3 7c4 0 5 12 9 12s5-12 9-12M6.5 13h11M9 16.5h6",
            Icon::Erode => "M5 4c0 5 7 5 7 10v7M12 4v10M19 4c0 5-7 5-7 10",
            Icon::Weather => "M3 18l5-10 3 6 4-9 6 13",
            Icon::Uplift => "M3 20l6-8 4 5 3-4 5 7M12 9v-6M9 6l3-3 3 3",
            Icon::Warp => "M3 7h18M3 16c2-5 4 5 6 0s4-5 6 0s4 5 6 0",
            Icon::Push => "M3 19c3 0 4-8 7-8s4 8 7 8M14 6h7M18 3l3 3-3 3",
            Icon::Noise => "M2 16l3-4 2 3 3-8 2 6 2-3 3 7 2-4 3 3",
            Icon::OceanRidge => "M3 9h6v6h6v-6h6M9 4v16M15 4v16",
            Icon::Range => "M2 19l5-8 3 4 4-9 4 6 4 7M6 7l3-2M13 5l3-2",
            Icon::Folds => {
                "M2 11c2.5 0 2.5-6 5-6s2.5 6 5 6 2.5-6 5-6 2.5 6 5 6M2 19c2.5 0 2.5-6 5-6s2.5 6 5 6 2.5-6 5-6 2.5 6 5 6"
            }
            Icon::Basin => "M12 21V3M12 16l-7-5M12 16l7-4M12 10l-5-5M12 10l5-6M5 11l-1-5M19 12l1-5",
            Icon::Seamounts => "M3 5c3-2 6 2 9 0s6-2 9 0M2 20l6-9h2l6 9M15 20l3.5-5 3.5 5",
            Icon::AbyssalHills => {
                "M3 5c3-2 6 2 9 0s6-2 9 0M2 19l3-6v6l3-5v5l3-7v7l3-5v5l3-6v6l3-4v4"
            }
            Icon::Margin => "M3 5c3-2 6 2 9 0s6-2 9 0M3 9h7l3 8c2 1.5 5 2.5 8 2.5",
            Icon::Hotspot => {
                "M14 6.5c0 -1.93 1.57 -3.5 3.5 -3.5s3.5 1.57 3.5 3.5s-1.57 3.5 -3.5 3.5s-3.5 -1.57 -3.5 -3.5\
                 M8.5 12.5c0 -1.38 1.12 -2.5 2.5 -2.5s2.5 1.12 2.5 2.5s-1.12 2.5 -2.5 2.5s-2.5 -1.12 -2.5 -2.5\
                 M4.5 16.8c0 -0.94 0.76 -1.7 1.7 -1.7s1.7 0.76 1.7 1.7s-0.76 1.7 -1.7 1.7s-1.7 -0.76 -1.7 -1.7\
                 M2 20c0 -0.55 0.45 -1 1 -1s1 0.45 1 1s-0.45 1 -1 1s-1 -0.45 -1 -1"
            }
            Icon::IslandChain => {
                "M2 19.5c1.7-1 3.3 1 5 0s3.3-1 5 0 3.3 1 5 0 3.3-1 5 0M3 15l3-8 2 2.5 2.5 5.5\
                 M12.5 15l2.5-5.5 2.5 5.5M19 15l1.5-2.5 1.5 2.5"
            }
            Icon::Plateau => "M3 5c3-2 6 2 9 0s6-2 9 0M2 20l2-4h2l2-5h8l2 5h2l2 4",
            Icon::Trench => "M3 5c3-2 6 2 9 0s6-2 9 0M2 13h6l3 7 3-9 7-2",
            Icon::Scarp => "M2 7h8l1 5h3l1 6h7M18 4v7M16 9l2 2l2-2",
            Icon::Mountains => "M2 20l4.5-8 2.5 3.5 5-11 4 7.5 2-3 2 11M11.5 10l2.5 1.5 2-2",
            Icon::Island => {
                "M2 19.5c1.7-1 3.3 1 5 0s3.3-1 5 0 3.3 1 5 0 3.3-1 5 0\
                 M3.5 16c2.5-.5 4-3 5.5-6l3-5 2.5 4 1.5-1c1.5 2.5 3 6.5 4.5 8"
            }
            Icon::Compress => "M2 20l6-7 3 3 4-6 7 10M15 2v6M12.5 5.5l2.5 2.5 2.5-2.5",
            Icon::Tilt => "M2 14l8-7v5l9-8v6h3M2 20l6-5M9 20l7-6M16 20l5-4.5",
            Icon::Continent => {
                "M8 3l5-1 3 2.5 3.5.5 1.5 4-2.5 3-.5 3.5-3 1.5-2 4-2.5-3-1-4.5-4-1.5-2-4.5 3-1.5z\
                 M2 18c1-.8 2-.8 3 0s2 .8 3 0M17 21c1-.8 2-.8 3 0s1.5.7 2 .3"
            }
            Icon::Coastline => {
                "M13 2l-2 3 2 2.5-1 2.5-7 1.5 7 1.5 1 2.5-2 2.5 2 2.5-2 2.5\
                 M17.5 5.5l2 1-1 2-2-1zM17.5 16l2.5.5-.5 2-2.5-.5z"
            }
            Icon::Land => {
                "M3 16l4.5-7 3 3.5 3.5-6.5 7 10\
                 M2 20c2-1.3 4-1.3 6 0s4 1.3 6 0 4-1.3 6 0"
            }
            Icon::Erosion => "M12 3C9 7 6 10 6 14c0 3.3 2.7 6 6 6s6-2.7 6-6c0-4-3-7-6-11z",
            Icon::SeaFloor => {
                "M2 6c2-1.3 4-1.3 6 0s4 1.3 6 0 4-1.3 6 0\
                 M2 19l5-3 3 2 4-5 3 3 5-2"
            }
            Icon::More => "",
            Icon::Move => {
                "M12 3v18M3 12h18M12 3l-3 3M12 3l3 3M12 21l-3-3M12 21l3-3\
                 M3 12l3-3M3 12l3 3M21 12l-3-3M21 12l-3 3"
            }
            Icon::Hand => {
                "M6 14V6c0-2.67 4-2.67 4 0v5M10 10.5V4c0-2.67 4-2.67 4 0v6.5\
                 M14 10.5V6c0-2.67 4-2.67 4 0v4.5\
                 M18 8.5c0-2.67 4-2.67 4 0V14c0 4.4-3.6 8-8 8h-2c-2.8 0-4.5-.9-6-2.3\
                 l-3.6-3.6c-1.9-1.9.9-4.7 2.8-2.8L6 14"
            }
            Icon::Undo => "M8 5L3 10l5 5M3 10h11c3.04 0 5.5 2.46 5.5 5.5s-2.46 5.5-5.5 5.5h-3",
            Icon::Redo => "M16 5l5 5-5 5M21 10H10c-3.04 0-5.5 2.46-5.5 5.5s2.46 5.5 5.5 5.5h3",
            Icon::Layers => "M12 4l9 5-9 5-9-5zM3 14l9 5 9-5",
            Icon::Map => "M3 6l6-2 6 2 6-2v14l-6 2-6-2-6 2zM9 4v14M15 6v14",
            Icon::Toolbox => "M4 9h16v10H4zM9 9V6h6v3M4 14h16",
            Icon::Attributes => "M5 3h14v18H5zM8 8h8M8 12h8M8 16h5",
            Icon::Trash => "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6",
            Icon::Brush => "M5 4v16M12 4v16M19 4v16",
            Icon::Close => "M6 6l12 12M18 6L6 18",
            Icon::Delete => "M9 6h12v12H9L3 12L9 6M12 9l6 6M18 9l-6 6",
            Icon::Back => "M15 6l-6 6 6 6",
            Icon::Down => "M6 9l6 6 6-6",
            Icon::Up => "M6 15l6-6 6 6",
            Icon::Open => "M9 6l6 6-6 6",
            Icon::Tick => "M5 12l5 5 9-10",
            Icon::Eye => "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z",
            Icon::EyeOff => "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM4 4l16 16",
            Icon::Raster => "M4 4h16v16H4zM4 12h16M12 4v16",
            Icon::Point => "",
            Icon::Line => "M4 18c4-10 8 2 16-12",
            Icon::Polygon => "M5 7l8-3 6 6-3 9-9-1z",
            Icon::PolygonBrush => "M3 17c2-6 6-2 9-7s6-5 9-3c-2 4-5 5-8 8s-7 5-10 2z",
            Icon::Plus => "M12 5v14M5 12h14",
            Icon::Lock => "M6 11h12v9H6zM8.5 11V8c0-4.67 7-4.67 7 0v3",
            Icon::UpDown => "M12 3v18M8 7l4-4 4 4M8 17l4 4 4-4",
            Icon::Cut => {
                "M9 6c0 1.66-1.34 3-3 3s-3-1.34-3-3 1.34-3 3-3 3 1.34 3 3z\
                 M9 18c0 1.66-1.34 3-3 3s-3-1.34-3-3 1.34-3 3-3 3 1.34 3 3z\
                 M20 4L8.12 15.88M14.47 14.48L20 20M8.12 8.12L12 12"
            }
            Icon::Copy => "M9 9h11v11H9zM5 15H4V4h11v1",
            Icon::Paste => "M8 4H6v17h12V4h-2M9 2h6v4H9z",
            Icon::TextCursor => "M9 4h6M9 20h6M12 4v16",
            Icon::Center => "M12 3v5M12 16v5M3 12h5M16 12h5",
            Icon::World => {
                "M12 3c4.97 0 9 4.03 9 9s-4.03 9-9 9-9-4.03-9-9 4.03-9 9-9z\
                 M12 3c2.5 2.5 3.5 5.5 3.5 9s-1 6.5-3.5 9c-2.5-2.5-3.5-5.5-3.5-9s1-6.5 3.5-9zM3 12h18"
            }
            Icon::Grid => "M12 3v18M3 12h18",
            Icon::Book => {
                "M3 5h6c1.66 0 3 1.34 3 3v12c0-1.1-.9-2-2-2H3zM21 5h-6c-1.66 0-3 1.34-3 3v12c0-1.1.9-2 2-2h7z"
            }
            Icon::Folder => "M3 5h6l2 3h10v11H3z",
            Icon::Search => "M15.5 15.5L20 20",
            Icon::Sort => "M4 7h16M7 12h10M10 17h4",
            Icon::Pause => "M9 6.5v11M15 6.5v11",
            Icon::Warning => "M12 3.5l9.5 16.5h-19zM12 10v4.5M12 17.4v.2",
            Icon::Laptop => "M5 5h14v10H5zM2 19h20",
            Icon::Cloud => {
                "M7 18H17.5C19.71 18.08 21.57 16.36 21.65 14.15C21.73 11.94 20.01 10.08 17.8 10\
                 C16.87 7.39 14.28 5.75 11.53 6.04C8.77 6.32 6.57 8.46 6.2 11.2\
                 C4.63 11.73 3.65 13.28 3.85 14.92C4.04 16.56 5.35 17.85 7 18z"
            }
            Icon::Squares => "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
            Icon::Polygonize => "M3 18l5-8 4 5 3-4 6 7zM3 21h18",
            Icon::Contours => {
                "M4 12c3-6 6 1 9-4s5-2 7-4M4 16c3-6 6 2 9-4s5-3 7-5M4 20c3-5 6 1 9-3s5-2 7-4"
            }
            Icon::Orient => "M4 4c4 2 3 7 7 9s5 5 9 7M15 20h5v-5",
            Icon::SmoothLine => "M3 17c3-8 6-8 9-4s6 4 9-4",
            Icon::Collections => "M4 4h16v2.5H4zM4 10.75h16v2.5H4zM4 17.5h16v2.5H4z",
            Icon::Simplify => "M3 17l5-7 4 4 4-8 5 9",
            Icon::Dissolve => "M4 5h16v14H4zM11 7v2M11 11v2M11 15v2M6 12h2",
            Icon::Clip => {
                "M3 9h18v6H3zM5.7 9C6.5 3.5 17.5 3.5 18.3 9M5.7 15C6.5 20.5 17.5 20.5 18.3 15"
            }
            Icon::Share => "M8.5 9.5H6.5v11h11v-11h-2M12 3.5v11M8.5 7l3.5-3.5L15.5 7",
            Icon::Legend => "M3 5h5v5H3zM3 14h5v5H3zM11 7.5h10M11 16.5h7",
            Icon::ScaleBar => "M3 9v6M21 9v6M3 12h18M12 10v4",
            Icon::NorthArrow => "M6 21l6-18 6 18M8.5 14h7",
            Icon::ColorKey => "M3 6h18v6H3zM9 6v6M15 6v6M3 16v3M12 16v3M21 16v3",
            Icon::Properties => {
                "M4 6h9M17 6h3M15 4v4M4 12h3M11 12h9M9 10v4M4 18h11M19 18h1M17 16v4"
            }
            Icon::Pin => "M9 3h6l-1 6 3.5 3.5h-11L10 9zM12 12.5V21",
            Icon::Panels => "M3 4h18v16H3zM3 9h18M10 9v11",
            Icon::Dock => "M3 4h18v16H3zM14 4v16M16.5 8h2M16.5 11h2",
            Icon::Pages => "M7 3h10v14H7zM4 7v14h10",
            Icon::Tag => "M3 12V4h8l10 10-8 8z",
            Icon::Projection => {
                "M12 6c4.97 0 9 2.69 9 6s-4.03 6-9 6-9-2.69-9-6 4.03-6 9-6z\
                 M12 6v12M3 12h18M6.5 7.5c1.5 3 1.5 6 0 9M17.5 7.5c-1.5 3-1.5 6 0 9"
            }
            Icon::LayoutGrid => "M4 4h16v16h-16zM4 9.33h16M4 14.67h16M9.33 4v16M14.67 4v16",
            Icon::Grip => "M5 8h14M5 12h14M5 16h14",
            Icon::Select => "M5 3l14 8-6 2-2 6z",
            Icon::Frame => "M6 6h12v12H6zM3 3h4v4H3zM17 3h4v4h-4zM3 17h4v4H3zM17 17h4v4h-4z",
            // A square with its top side redrawn as a curve.
            Icon::Reshape => "M6 8v12h12V8M6 8c2-6 10-6 12 0",
            Icon::PolygonAdd => "M3 8l7-4 5 5-2 7-8-1zM19 13v8M15 17h8",
            Icon::PolygonSubtract => "M3 8l7-4 5 5-2 7-8-1zM15 17h8",
            Icon::River => "M17 6c-5 2-1 6-6 8s-2 6-8 7",
            Icon::Split => "M4 6h16v12H4zM14 2L10 22",
            // A back square with the overlap of a front square cut away, and
            // the front square as an outline.
            Icon::Subtract => "M3 3h12v6H9v6H3zM9 9h12v12H9z",
            Icon::Merge => "M3 3h11v7h7v11H10v-7H3z",
            Icon::Vertex => "M4 18L10 8l10 4M2 16h4v4H2zM8 6h4v4H8zM18 10h4v4h-4z",
            Icon::Shared => "M3 5h9v14H3zM12 5h9v14h-9zM10.5 10.5h3v3h-3z",
            Icon::Section => "M3 8c3-5 6-5 9 0s6 5 9 0M3 13c3-5 6-5 9 0s6 5 9 0M3 20h18",
            Icon::Measure => "M3 17L17 3l4 4L7 21zM7 13l2 2M10 10l3 3M13 7l2 2",
            Icon::Eyedropper => {
                "M2 22l1-1h3l9-9M3 21v-3l9-9M11 7l6 6M15 6l3.4-3.4c.8-.8 2.2-.8 3 0s.8 2.2 0 3L18 9"
            }
            Icon::Magnet => {
                "M5 4h4v8c0 1.66 1.34 3 3 3s3-1.34 3-3V4h4v8c0 3.87-3.13 7-7 7s-7-3.13-7-7zM5 8h4M15 8h4"
            }
            Icon::Reset | Icon::Restart => {
                "M4 4v5h5M4.5 9c1.4-3 4.2-5 7.5-5 4.4 0 8 3.6 8 8s-3.6 8-8 8c-3.5 0-6.5-2.2-7.6-5.4"
            }
            Icon::Terrain => "M2 19h20M3.5 19l5.5-9 3.5 5 2.5-3.5 5.5 7.5",
            Icon::Star => {
                "M12 1.5v4M12 18.5v4M1.5 12h4M18.5 12h4\
                 M5.6 5.6l1.6 1.6M16.8 16.8l1.6 1.6M5.6 18.4l1.6-1.6M16.8 7.2l1.6-1.6"
            }
            Icon::Orbit => {
                "M20.66 7C22.04 9.39 19.28 13.57 14.5 16.33S4.72 19.39 3.34 17 \
                 4.72 10.43 9.5 7.67 19.28 4.61 20.66 7z"
            }
            Icon::Rotation => {
                "M9.3 2.5l5.4 19M15.5 3.2C17.39 3.86 19.01 5.12 20.1 6.8\
                 M20.1 6.8l.3-2.6M20.1 6.8l-2.6-.2"
            }
            Icon::Air => {
                "M3 7c2.5-2 5 2 7.5 0s5-2 7.5 0 2 1 3 0M3 12c2.5-2 5 2 7.5 0s5-2 7.5 0 2 1 3 0\
                 M3 17c2.5-2 5 2 7.5 0s5-2 7.5 0 2 1 3 0"
            }
            Icon::Moons => "",
            Icon::Presets => {
                "M8 4.5h8c.55 0 1 .45 1 1V20c0 .55-.45 1-1 1H8c-.55 0-1-.45-1-1V5.5c0-.55.45-1 1-1z\
                 M7 7.5L3.6 9c-.5.25-.7.8-.5 1.3l3.9 8.8M17 7.5l3.4 1.5c.5.25.7.8.5 1.3L17 19.1"
            }
            Icon::Play => "M8 5.5v13l10.5-6.5z",
            Icon::Run => "M3 12h4l3-7 4 14 3-7h4",
            Icon::ResetPins => {
                "M4 4v5h5M4.5 9c1.4-3 4.2-5 7.5-5 4.4 0 8 3.6 8 8s-3.6 8-8 8c-3.5 0-6.5-2.2-7.6-5.4\
                 M10.5 7.5h3l-.5 3 1.75 1.75h-5.5L11 10.5zM12 12.25V16.5"
            }
        }
    }

    /// Circles: center, radius, and filled or not.
    fn circles(self) -> &'static [(f32, f32, f32, bool)] {
        match self {
            Icon::Brush => &[
                (5.0, 9.0, 2.0, true),
                (12.0, 15.0, 2.0, true),
                (19.0, 8.0, 2.0, true),
            ],
            Icon::Eye | Icon::EyeOff | Icon::Point => &[(12.0, 12.0, 3.0, false)],
            Icon::Grid => &[(12.0, 12.0, 9.0, false)],
            Icon::Search => &[(10.5, 10.5, 6.5, false)],
            Icon::Reshape => &[(6.0, 8.0, 1.5, true), (18.0, 8.0, 1.5, true)],
            Icon::Tag => &[(7.5, 8.5, 1.5, true)],
            Icon::Orient => &[(4.0, 4.0, 1.5, true)],
            Icon::River => &[(18.5, 4.5, 2.0, true)],
            Icon::Simplify => &[
                (3.0, 17.0, 1.2, true),
                (8.0, 10.0, 1.2, true),
                (12.0, 14.0, 1.2, true),
                (16.0, 6.0, 1.2, true),
                (21.0, 15.0, 1.2, true),
            ],
            Icon::Star => &[(12.0, 12.0, 3.5, false)],
            Icon::Orbit => &[(12.0, 12.0, 2.0, false), (19.3, 5.8, 2.2, true)],
            Icon::Rotation => &[(12.0, 12.0, 6.0, false)],
            Icon::Moons => &[(10.0, 13.0, 6.5, false), (18.5, 5.5, 2.5, false)],
            Icon::More => &[
                (5.0, 12.0, 1.5, true),
                (12.0, 12.0, 1.5, true),
                (19.0, 12.0, 1.5, true),
            ],
            _ => &[],
        }
    }
}

/// Splits a path into commands. A command is a letter and its numbers.
fn tokens(d: &str) -> Vec<(char, Vec<f32>)> {
    let mut out: Vec<(char, Vec<f32>)> = Vec::new();
    let mut number = String::new();
    let flush = |number: &mut String, out: &mut Vec<(char, Vec<f32>)>| {
        if let (Ok(v), Some(last)) = (number.parse(), out.last_mut()) {
            last.1.push(v);
        }
        number.clear();
    };
    for c in d.chars() {
        match c {
            c if c.is_ascii_alphabetic() => {
                flush(&mut number, &mut out);
                out.push((c, Vec::new()));
            }
            '-' => {
                flush(&mut number, &mut out);
                number.push(c);
            }
            '.' if number.contains('.') => {
                flush(&mut number, &mut out);
                number.push(c);
            }
            c if c.is_ascii_digit() || c == '.' => number.push(c),
            _ => flush(&mut number, &mut out),
        }
    }
    flush(&mut number, &mut out);
    out
}

/// The points of a cubic curve after its start.
fn cubic(p: [Pos2; 4], out: &mut Vec<Pos2>) {
    const STEPS: usize = 12;
    for i in 1..=STEPS {
        let t = i as f32 / STEPS as f32;
        let u = 1.0 - t;
        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        out.push(pos2(
            w[0] * p[0].x + w[1] * p[1].x + w[2] * p[2].x + w[3] * p[3].x,
            w[0] * p[0].y + w[1] * p[1].y + w[2] * p[2].y + w[3] * p[3].y,
        ));
    }
}

/// The lines of a path, in path units. A closed line ends at its first point.
pub fn parse(d: &str) -> Vec<Vec<Pos2>> {
    let mut lines: Vec<Vec<Pos2>> = Vec::new();
    let mut at = Pos2::ZERO;
    // The second control point of the last curve.
    let mut control: Option<Pos2> = None;
    for (command, numbers) in tokens(d) {
        let relative = command.is_ascii_lowercase();
        let base = |at: Pos2| {
            if relative {
                at.to_vec2()
            } else {
                egui::Vec2::ZERO
            }
        };
        let command = command.to_ascii_uppercase();
        let size = match command {
            'M' | 'L' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' => 4,
            _ => 0,
        };
        if command == 'Z' {
            if let Some(line) = lines.last_mut()
                && let Some(first) = line.first().copied()
            {
                line.push(first);
                at = first;
            }
            control = None;
            continue;
        }
        if size == 0 {
            continue;
        }
        for (index, n) in numbers.chunks_exact(size).enumerate() {
            let origin = base(at);
            let point = |i: usize| pos2(n[i], n[i + 1]) + origin;
            let mut next_control = None;
            match command {
                'M' if index == 0 => {
                    at = point(0);
                    lines.push(vec![at]);
                    continue;
                }
                'M' | 'L' => at = point(0),
                'H' => at = pos2(n[0] + origin.x, at.y),
                'V' => at = pos2(at.x, n[0] + origin.y),
                _ => {
                    let (c1, c2, end) = if command == 'C' {
                        (point(0), point(2), point(4))
                    } else {
                        let c1 = control.map_or(at, |c| at + (at - c));
                        (c1, point(0), point(2))
                    };
                    if let Some(line) = lines.last_mut() {
                        cubic([at, c1, c2, end], line);
                        // The last point is `end`. The code below adds it again.
                        line.pop();
                    }
                    next_control = Some(c2);
                    at = end;
                }
            }
            control = next_control;
            if let Some(line) = lines.last_mut() {
                line.push(at);
            }
        }
    }
    lines
}

/// Paints an icon at the center of a rectangle. `size` is the side of the icon.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, size: f32, color: Color32) {
    let color = opaque(color);
    let scale = size / 24.0;
    let origin = rect.center() - egui::vec2(size, size) / 2.0;
    let place = |p: Pos2| origin + p.to_vec2() * scale;
    let width = 1.6 * size / 22.0;
    let stroke = egui::Stroke::new(width, color);
    for line in parse(icon.path()) {
        let mut points: Vec<Pos2> = line.into_iter().map(place).collect();
        if icon == Icon::Play {
            points.pop();
            painter.add(egui::Shape::convex_polygon(points, color, stroke));
            continue;
        }
        // Egui has no round line ends.
        if let (Some(first), Some(last)) = (points.first(), points.last())
            && first != last
        {
            painter.circle_filled(*first, width / 2.0, color);
            painter.circle_filled(*last, width / 2.0, color);
        }
        painter.add(egui::Shape::line(points, stroke));
    }
    for &(x, y, radius, filled) in icon.circles() {
        let center = place(pos2(x, y));
        if filled {
            painter.circle_filled(center, radius * scale, color);
        } else {
            painter.circle_stroke(center, radius * scale, stroke);
        }
    }
}

/// Paints the pin icon as `paint` does. A filled pin has its head filled.
pub fn paint_pin(painter: &egui::Painter, rect: Rect, size: f32, color: Color32, filled: bool) {
    if filled {
        let color = opaque(color);
        let scale = size / 24.0;
        let origin = rect.center() - egui::vec2(size, size) / 2.0;
        let place = |(x, y): (f32, f32)| origin + egui::vec2(x, y) * scale;
        // The head of the pin is not convex, so it is two convex parts.
        for part in [
            [(9.0, 3.0), (15.0, 3.0), (14.0, 9.0), (10.0, 9.0)],
            [(10.0, 9.0), (14.0, 9.0), (17.5, 12.5), (6.5, 12.5)],
        ] {
            let points = part.into_iter().map(place).collect();
            painter.add(egui::Shape::convex_polygon(
                points,
                color,
                egui::Stroke::NONE,
            ));
        }
    }
    paint(painter, rect, Icon::Pin, size, color);
}

/// The color that a translucent color gives over the fill of a card. The
/// strokes of an icon overlap, and a translucent color is darker where they
/// overlap.
fn opaque(color: Color32) -> Color32 {
    let [r, g, b, _] = theme::glass_tone().to_opaque().to_srgba_unmultiplied();
    let keep = 1.0 - color.a() as f32 / 255.0;
    let mix = |c: u8, b: u8| (c as f32 + b as f32 * keep).round().min(255.0) as u8;
    Color32::from_rgb(mix(color.r(), r), mix(color.g(), g), mix(color.b(), b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_relative_lines_and_a_close_gives_one_closed_line() {
        let lines = parse("M4 20l4-1 11-11-3-3L5 16z");
        let want = [(4, 20), (8, 19), (19, 8), (16, 5), (5, 16), (4, 20)];
        let want: Vec<Pos2> = want
            .iter()
            .map(|&(x, y)| pos2(x as f32, y as f32))
            .collect();
        assert_eq!(lines, vec![want]);
    }

    #[test]
    fn a_path_with_two_moves_gives_two_lines() {
        let lines = parse("M4 9h16v10H4zM9 9V6h6v3");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), 5);
        assert_eq!(
            lines[1],
            vec![
                pos2(9.0, 9.0),
                pos2(9.0, 6.0),
                pos2(15.0, 6.0),
                pos2(15.0, 9.0)
            ]
        );
    }

    #[test]
    fn a_smooth_curve_mirrors_the_control_point_of_the_curve_before_it() {
        let lines = parse("M3 18c4 0 5-11 9-11s5 11 9 11");
        let line = &lines[0];
        assert_eq!(line.len(), 25);
        assert_eq!(line[12], pos2(12.0, 7.0));
        assert_eq!(line[24], pos2(21.0, 18.0));
        // The top of the hill is flat, so the points next to it are at the same height.
        assert!((line[11].y - line[13].y).abs() < 1e-3);
    }

    #[test]
    fn numbers_without_a_space_between_them_are_separate() {
        assert_eq!(
            tokens("s-2.46 5.5-5.5.5"),
            vec![('s', vec![-2.46, 5.5, -5.5, 0.5])]
        );
    }

    #[test]
    fn a_translucent_color_becomes_opaque_and_an_opaque_color_stays() {
        let faded = opaque(theme::mute().gamma_multiply(theme::OFF));
        assert_eq!(faded.a(), 255);
        assert!(faded.r() < theme::mute().r());
        assert_eq!(opaque(theme::text_color()), theme::text_color());
    }

    #[test]
    fn an_empty_path_gives_no_lines() {
        assert!(parse("").is_empty());
        assert_eq!(
            parse("M3 19l7-13 4 7 7 6"),
            vec![vec![
                pos2(3.0, 19.0),
                pos2(10.0, 6.0),
                pos2(14.0, 13.0),
                pos2(21.0, 19.0)
            ]]
        );
    }

    #[test]
    fn each_icon_stays_in_its_box() {
        for icon in [
            Icon::Raise,
            Icon::Lower,
            Icon::Smooth,
            Icon::Flatten,
            Icon::Paint,
            Icon::Terrace,
            Icon::Shape,
            Icon::Carve,
            Icon::Ridge,
            Icon::Deposit,
            Icon::Erode,
            Icon::Weather,
            Icon::Uplift,
            Icon::Warp,
            Icon::Push,
            Icon::Noise,
            Icon::OceanRidge,
            Icon::Range,
            Icon::Folds,
            Icon::Basin,
            Icon::Seamounts,
            Icon::AbyssalHills,
            Icon::Margin,
            Icon::Hotspot,
            Icon::IslandChain,
            Icon::Plateau,
            Icon::Trench,
            Icon::Scarp,
            Icon::Mountains,
            Icon::Island,
            Icon::Compress,
            Icon::Tilt,
            Icon::Continent,
            Icon::Coastline,
            Icon::Land,
            Icon::Erosion,
            Icon::SeaFloor,
            Icon::More,
            Icon::Move,
            Icon::Hand,
            Icon::Undo,
            Icon::Redo,
            Icon::Layers,
            Icon::Map,
            Icon::Toolbox,
            Icon::Attributes,
            Icon::Trash,
            Icon::Brush,
            Icon::Close,
            Icon::Back,
            Icon::Down,
            Icon::Up,
            Icon::Open,
            Icon::Tick,
            Icon::Eye,
            Icon::EyeOff,
            Icon::Raster,
            Icon::Point,
            Icon::Line,
            Icon::Polygon,
            Icon::PolygonBrush,
            Icon::Plus,
            Icon::TextCursor,
            Icon::Center,
            Icon::Reset,
            Icon::World,
            Icon::Grid,
            Icon::LayoutGrid,
            Icon::Delete,
            Icon::Select,
            Icon::Frame,
            Icon::Reshape,
            Icon::PolygonAdd,
            Icon::PolygonSubtract,
            Icon::River,
            Icon::Measure,
            Icon::Section,
            Icon::Split,
            Icon::Subtract,
            Icon::Merge,
            Icon::Vertex,
            Icon::Shared,
            Icon::Grip,
            Icon::Eyedropper,
            Icon::Pin,
            Icon::ResetPins,
            Icon::Panels,
            Icon::Dock,
            Icon::Pages,
            Icon::Tag,
            Icon::Projection,
            Icon::Book,
            Icon::Folder,
            Icon::Legend,
            Icon::ScaleBar,
            Icon::NorthArrow,
            Icon::ColorKey,
            Icon::Share,
            Icon::Polygonize,
            Icon::Contours,
            Icon::Orient,
            Icon::SmoothLine,
            Icon::Collections,
            Icon::Simplify,
            Icon::Dissolve,
            Icon::Clip,
            Icon::Lock,
            Icon::UpDown,
            Icon::Cut,
            Icon::Copy,
            Icon::Paste,
            Icon::Search,
            Icon::Sort,
            Icon::Pause,
            Icon::Warning,
            Icon::Laptop,
            Icon::Cloud,
            Icon::Squares,
            Icon::Terrain,
            Icon::Star,
            Icon::Orbit,
            Icon::Rotation,
            Icon::Air,
            Icon::Moons,
            Icon::Presets,
            Icon::Play,
            Icon::Restart,
            Icon::Run,
        ] {
            let lines = parse(icon.path());
            let circles = icon.circles();
            assert!(!lines.is_empty() || !circles.is_empty(), "{icon:?}");
            for p in lines.iter().flatten() {
                assert!(
                    (0.0..=24.0).contains(&p.x) && (0.0..=24.0).contains(&p.y),
                    "{icon:?} {p:?}"
                );
            }
            for &(x, y, radius, _) in circles {
                assert!(x - radius >= 0.0 && x + radius <= 24.0, "{icon:?}");
                assert!(y - radius >= 0.0 && y + radius <= 24.0, "{icon:?}");
            }
        }
    }
}
