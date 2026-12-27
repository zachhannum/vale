//! The one check that turns a tool or a brush mode off, with the reason
//! that the UI shows for it.

use vale_store::{GeometryKind, LayerId, LayerKind, RasterId};
use vale_terrain::Mode;

use super::{AppState, LayerRef, pad};
use crate::globe::{Tool, brush};

/// A kind of layer that a tool needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Raster,
    Height,
    Vector,
    Line,
    Polygon,
    Point,
    LineOrPolygon,
}

impl Need {
    /// The need of a tool that works in layers of `kinds`.
    fn of(kinds: &[GeometryKind]) -> Need {
        use GeometryKind::*;
        match kinds {
            [Line] => Need::Line,
            [Polygon] => Need::Polygon,
            [Point] => Need::Point,
            [Line, Polygon] | [Polygon, Line] => Need::LineOrPolygon,
            _ => Need::Vector,
        }
    }
}

/// Why a tool or a brush mode is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// The project has no layer of the kind.
    Add(Need),
    /// The project has a layer of the kind, and the selected layer is not one.
    Select(Need),
    /// The selected layer is hidden.
    Hidden,
    /// No checked collection holds the selected layer.
    Unchecked,
    /// This device cannot show the selected raster layer.
    Unsupported,
    /// The heightmap of the selected raster layer is not ready.
    Loading,
    /// The heightmap of the selected raster layer does not fit in memory.
    NoMemory,
}

impl Block {
    /// The reason that the UI shows. It names the step that turns the tool on.
    pub fn text(self) -> &'static str {
        use Need::*;
        match self {
            Block::Add(Raster) => "Add a raster layer",
            Block::Add(Height) => "Add a height layer",
            Block::Add(Vector) => "Add a vector layer",
            Block::Add(Line) => "Add a line layer",
            Block::Add(Polygon) => "Add a polygon layer",
            Block::Add(Point) => "Add a point layer",
            Block::Add(LineOrPolygon) => "Add a line or polygon layer",
            Block::Select(Raster) => "Select a raster layer",
            Block::Select(Height) => "Select a height layer",
            Block::Select(Vector) => "Select a vector layer",
            Block::Select(Line) => "Select a line layer",
            Block::Select(Polygon) => "Select a polygon layer",
            Block::Select(Point) => "Select a point layer",
            Block::Select(LineOrPolygon) => "Select a line or polygon layer",
            Block::Hidden => "Show the layer",
            Block::Unchecked => "Check a collection of the layer",
            Block::Unsupported => "This device cannot show the layer",
            Block::Loading => "The layer is loading",
            Block::NoMemory => "Not enough memory to paint the layer",
        }
    }
}

/// What the tools can edit now. `AppState::blocks` makes it.
#[derive(Clone, Copy, Debug)]
pub struct Blocks {
    /// `None`: the brush can paint the selected raster layer.
    raster: Option<Block>,
    /// `None`: the selected raster layer is a height layer.
    height: Option<Block>,
    /// The kind of the selected vector layer, and why the tools cannot
    /// edit it. `None`: no vector layer is selected.
    vector: Option<(GeometryKind, Option<Block>)>,
    /// The project has a line, a polygon, a point layer.
    has: [bool; 3],
}

fn index(kind: GeometryKind) -> usize {
    match kind {
        GeometryKind::Line => 0,
        GeometryKind::Polygon => 1,
        GeometryKind::Point => 2,
    }
}

impl Blocks {
    /// Why the brush cannot paint in `mode`.
    pub fn brush(&self, mode: Mode) -> Option<Block> {
        let height = self.height.filter(|_| brush::needs_height(mode));
        height.or(self.raster)
    }

    /// Why the brush cannot paint in any mode.
    pub fn raster(&self) -> Option<Block> {
        self.raster
    }

    /// Why a tool that works in layers of `kinds` is off.
    pub fn kinds(&self, kinds: &[GeometryKind]) -> Option<Block> {
        if let Some((kind, block)) = self.vector
            && kinds.contains(&kind)
        {
            return block;
        }
        let has = kinds.iter().any(|k| self.has[index(*k)]);
        let need = Need::of(kinds);
        Some(if has {
            Block::Select(need)
        } else {
            Block::Add(need)
        })
    }

    /// Why the tools of the Vector cell are all off.
    pub fn vector(&self) -> Option<Block> {
        self.kinds(&[
            GeometryKind::Line,
            GeometryKind::Polygon,
            GeometryKind::Point,
        ])
    }

    /// Why `tool` is off. The brush is off only if it cannot paint in any
    /// mode.
    pub fn tool(&self, tool: Tool) -> Option<Block> {
        if tool == Tool::Brush {
            return self.raster;
        }
        let vector = pad::VECTOR_TOOLS.iter().find(|v| v.tool == tool);
        vector.and_then(|v| self.kinds(v.kinds))
    }

    /// The kind of the selected vector layer, if the tools can edit it.
    pub fn vector_kind(&self) -> Option<GeometryKind> {
        self.vector.filter(|v| v.1.is_none()).map(|v| v.0)
    }
}

impl AppState {
    /// True if the brush has the mode. Only the experiment "Rock stack" has the
    /// Folds mode.
    pub fn has_mode(&self, mode: Mode) -> bool {
        mode != Mode::Folds || self.settings.feature(crate::settings::Feature::RockStack)
    }

    /// What the tools can edit now.
    pub fn blocks(&self) -> Blocks {
        let project = &self.doc.project;
        let raster = match self.raster_target() {
            Err(block) => Some(block),
            Ok(_) if self.globe.paintable => None,
            Ok(id) if self.memory_note.as_ref().is_some_and(|n| n.0 == id) => Some(Block::NoMemory),
            Ok(_) => Some(Block::Loading),
        };
        let selected = match self.selected_layer {
            Some(LayerRef::Raster(id)) => project.raster(id),
            _ => None,
        };
        let height = match selected {
            Some(raster) if super::is_height(raster) => None,
            _ if project.rasters().iter().any(super::is_height) => {
                Some(Block::Select(Need::Height))
            }
            _ => Some(Block::Add(Need::Height)),
        };
        let vector = match self.selected_layer {
            Some(LayerRef::Vector(id)) => project.layer(id).and_then(|layer| match layer.kind {
                LayerKind::Vector(kind) => Some((kind, self.vector_target().err())),
                _ => None,
            }),
            _ => None,
        };
        let mut has = [false; 3];
        for layer in project.layers() {
            if let LayerKind::Vector(kind) = layer.kind {
                has[index(kind)] = true;
            }
        }
        Blocks {
            raster,
            height,
            vector,
            has,
        }
    }

    /// The raster layer that the brush paints, if the globe has its
    /// heightmap.
    pub(crate) fn raster_target(&self) -> Result<RasterId, Block> {
        let project = &self.doc.project;
        let Some(LayerRef::Raster(id)) = self.selected_layer else {
            return Err(match project.rasters().is_empty() {
                true => Block::Add(Need::Raster),
                false => Block::Select(Need::Raster),
            });
        };
        if !self.globe.holds(id) {
            return Err(Block::Unsupported);
        }
        let layer = project
            .raster_layer(id)
            .ok_or(Block::Select(Need::Raster))?;
        self.shown(layer.id).map(|_| id)
    }

    /// The vector layer that the tools edit, with its kind.
    pub(crate) fn vector_target(&self) -> Result<(LayerId, GeometryKind), Block> {
        let project = &self.doc.project;
        let selected = match self.selected_layer {
            Some(LayerRef::Vector(id)) => project.layer(id),
            _ => None,
        };
        let Some(layer) = selected else {
            return Err(self.blocks_no_vector());
        };
        let LayerKind::Vector(kind) = layer.kind else {
            return Err(self.blocks_no_vector());
        };
        self.shown(layer.id).map(|_| (layer.id, kind))
    }

    fn blocks_no_vector(&self) -> Block {
        let vector = |l: &vale_store::Layer| matches!(l.kind, LayerKind::Vector(_));
        match self.doc.project.layers().iter().any(vector) {
            true => Block::Select(Need::Vector),
            false => Block::Add(Need::Vector),
        }
    }

    /// Why the globe does not draw a layer.
    fn shown(&self, id: LayerId) -> Result<(), Block> {
        let project = &self.doc.project;
        let layer = project.layer(id).ok_or(Block::Hidden)?;
        if !layer.visible {
            return Err(Block::Hidden);
        }
        let drawn = project.drawn_layers().iter().any(|l| l.id == id);
        if drawn { Ok(()) } else { Err(Block::Unchecked) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::pad::ModeGroup;

    #[test]
    fn each_reason_is_one_phrase_with_no_period() {
        use Need::*;
        let needs = [Raster, Height, Vector, Line, Polygon, Point, LineOrPolygon];
        let mut blocks: Vec<Block> = needs.iter().map(|n| Block::Add(*n)).collect();
        blocks.extend(needs.iter().map(|n| Block::Select(*n)));
        blocks.extend([
            Block::Hidden,
            Block::Unchecked,
            Block::Unsupported,
            Block::Loading,
            Block::NoMemory,
        ]);
        for block in blocks {
            let text = block.text();
            assert!(!text.contains('.'), "{text}");
            assert!(text.starts_with(char::is_uppercase), "{text}");
        }
    }

    fn blocks(raster: Option<Block>, height: Option<Block>) -> Blocks {
        Blocks {
            raster,
            height,
            vector: None,
            has: [false; 3],
        }
    }

    #[test]
    fn a_terrain_mode_asks_for_a_height_layer_first() {
        let b = blocks(Some(Block::Hidden), Some(Block::Select(Need::Height)));
        assert_eq!(b.brush(Mode::Carve), Some(Block::Select(Need::Height)));
        assert_eq!(b.brush(Mode::Raise), Some(Block::Hidden));
        let b = blocks(Some(Block::Hidden), None);
        assert_eq!(b.brush(Mode::Carve), Some(Block::Hidden));
        let b = blocks(None, Some(Block::Add(Need::Height)));
        assert_eq!(b.brush(Mode::Raise), None);
        assert_eq!(b.brush(Mode::Carve), Some(Block::Add(Need::Height)));
    }

    #[test]
    fn a_vector_tool_asks_for_a_layer_of_its_kind() {
        let mut b = blocks(None, None);
        assert_eq!(b.tool(Tool::Line), Some(Block::Add(Need::Line)));
        assert_eq!(b.tool(Tool::Polygon), Some(Block::Add(Need::Polygon)));
        assert_eq!(b.tool(Tool::Point), Some(Block::Add(Need::Point)));
        assert_eq!(b.tool(Tool::Split), Some(Block::Add(Need::LineOrPolygon)));
        assert_eq!(b.vector(), Some(Block::Add(Need::Vector)));
        b.has = [false, true, false];
        assert_eq!(b.tool(Tool::Line), Some(Block::Add(Need::Line)));
        assert_eq!(b.tool(Tool::Polygon), Some(Block::Select(Need::Polygon)));
        assert_eq!(
            b.tool(Tool::Vertex),
            Some(Block::Select(Need::LineOrPolygon))
        );
        assert_eq!(b.vector(), Some(Block::Select(Need::Vector)));
        b.vector = Some((GeometryKind::Polygon, None));
        assert_eq!(b.tool(Tool::Polygon), None);
        assert_eq!(b.tool(Tool::PolygonBrush), None);
        assert_eq!(b.tool(Tool::Vertex), None);
        assert_eq!(b.tool(Tool::Point), Some(Block::Add(Need::Point)));
        assert_eq!(b.vector_kind(), Some(GeometryKind::Polygon));
        b.vector = Some((GeometryKind::Polygon, Some(Block::Hidden)));
        assert_eq!(b.tool(Tool::Polygon), Some(Block::Hidden));
        assert_eq!(b.vector(), Some(Block::Hidden));
        assert_eq!(b.vector_kind(), None);
        assert_eq!(b.tool(Tool::Pan), None);
    }

    /// The brush cells of the iPad check one mode of a group. This holds
    /// because each mode of a group has the same need of a height layer.
    #[test]
    fn the_modes_of_a_group_have_one_need() {
        for group in ModeGroup::ALL {
            let first = brush::needs_height(group.first());
            for (_, _, mode) in group.modes() {
                assert_eq!(brush::needs_height(*mode), first, "{mode:?}");
            }
        }
    }
}
