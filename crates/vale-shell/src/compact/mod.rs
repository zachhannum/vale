//! The compact layout of a phone: a screen less than 600 points wide.
//! Below `RAIL_FROM`, a floating card of rows is at the bottom, and a
//! panel is a sheet that grows up from it. From `RAIL_FROM`, such as the
//! outer screen of iPhone Duo, a rail stands at the right inset, and the
//! sheet is beside it. The app fills the rows and the rail. All sizes are
//! in points.

use eframe::egui::{self, CornerRadius, Rect, pos2};

use crate::pad::metrics::{ROW, WidthClass};
use crate::pad::theme;

pub mod sheet;

pub use sheet::{SheetHost, SheetLayout, SheetState};

/// The space from a card to the edge of the screen.
pub const MARGIN: f32 = 16.0;
/// The space between the top row and the cards below it.
pub const GAP: f32 = 12.0;
/// The space from the status bar to the top row.
pub const TOP_GAP: f32 = 4.0;
/// The space between two cards of the row layout.
pub const ROW_GAP: f32 = 8.0;
/// The width of the rail.
pub const COLUMN: f32 = 56.0;
/// The space from the edge of the rail to its cells.
pub const COLUMN_INSET: f32 = 6.0;
/// The height of an open sheet, about half the height of a phone.
pub const SHEET_HEIGHT: f32 = 452.0;
/// A screen lower than this opens the sheet at half its height, such as
/// Split View on the inner screen of iPhone Duo.
pub const SHORT_SCREEN: f32 = 834.0;
/// The space at the top of a glass sheet that holds its grabber, above the
/// title row.
pub const GRABBER_SPACE: f32 = 10.0;
/// A compact screen of this width or more has the rail. A narrower screen
/// has the rows.
pub const RAIL_FROM: f32 = 450.0;
/// The radius of a corner of the display of an iPhone.
pub const PHONE_CORNER: f32 = 55.0;
/// The radius of a round corner of the display of iPhone Duo.
pub const DUO_CORNER: f32 = 50.0;
/// The radius of a corner of the outer screen of iPhone Duo at the hinge.
pub const DUO_HINGE_CORNER: f32 = 14.0;
/// A compact screen narrower than this with no camera is one half of the
/// inner screen of iPhone Duo in Split View. Half of an iPad is wider.
pub const DUO_SPLIT: f32 = 500.0;
/// The space between the highlight of a cell, or the track of a slider,
/// and the edge of the floating card of the rows, on each side. It is also
/// the space between the highlights of two rows. The radius of the card is
/// the radius of the highlight plus this space.
pub const BAR_PAD: f32 = 8.0;
/// The space between the top of the floating card of the rows and the
/// highlights of its first row. The space below the last row also holds
/// the bottom band, so the top has more than `BAR_PAD`.
pub const BAR_TOP_PAD: f32 = 12.0;
/// The space between a cell and its highlight.
pub const CELL_INSET: f32 = 2.0;
/// The space between the edge of the floating card and the cells inside.
pub const BAR_CELL_INSET: f32 = BAR_PAD - CELL_INSET;

/// The bands at the screen edges that the system uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bands {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

impl Bands {
    /// The status bar is 24 points high, and the home indicator is 20 points high.
    pub const MIN: Bands = Bands {
        top: 24.0,
        bottom: 20.0,
        left: 0.0,
        right: 0.0,
    };

    /// The bands of a screen with this safe area.
    pub fn new(screen: Rect, safe: Rect) -> Bands {
        Bands {
            top: (safe.top() - screen.top()).max(Bands::MIN.top),
            bottom: (screen.bottom() - safe.bottom()).max(Bands::MIN.bottom),
            left: (safe.left() - screen.left()).max(0.0),
            right: (screen.right() - safe.right()).max(0.0),
        }
    }

    /// The bands of the screen of `ctx`, with the camera region `camera`.
    pub fn of(ctx: &egui::Context, camera: Option<Rect>) -> Bands {
        let screen = ctx.viewport_rect();
        Bands::new(screen, ctx.content_rect()).free_camera_side(screen, camera)
    }

    /// A side band that holds a camera at a top corner is free, and the
    /// layout keeps out of the camera region alone. The outer screen of
    /// iPhone Duo has such a band, the column of the status bar.
    pub fn free_camera_side(mut self, screen: Rect, camera: Option<Rect>) -> Bands {
        let Some(camera) = camera else {
            return self;
        };
        if camera.bottom() > screen.top() + self.top + TOP_GAP + ROW {
            return self;
        }
        let x = camera.center().x;
        if self.right > 0.0 && x >= screen.right() - self.right {
            self.right = 0.0;
        }
        if self.left > 0.0 && x <= screen.left() + self.left {
            self.left = 0.0;
        }
        self
    }
}

/// The radii of the corners of the display at the bottom left and the
/// bottom right of the screen. `None`: the edge is not at a corner of the
/// display, such as the middle of the inner screen of iPhone Duo in Split
/// View.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayCorners {
    pub left: Option<f32>,
    pub right: Option<f32>,
}

/// The corners of the display of a compact screen. A compact screen with
/// a camera at a top corner is the outer screen of iPhone Duo, with the
/// hinge at the other side. A screen from `RAIL_FROM` to `DUO_SPLIT` with
/// no camera is one half of the inner screen in Split View, and the app
/// is at the left. Another screen gives `None`, such as an iPad window.
pub fn display_corners(screen: Rect, camera: Option<Rect>) -> DisplayCorners {
    let width = screen.width();
    if width < RAIL_FROM {
        return DisplayCorners {
            left: Some(PHONE_CORNER),
            right: Some(PHONE_CORNER),
        };
    }
    let none = DisplayCorners {
        left: None,
        right: None,
    };
    if WidthClass::of(width) != WidthClass::Compact {
        return none;
    }
    match camera.filter(|c| c.top() < screen.top() + ROW) {
        Some(c) if c.center().x > screen.center().x => DisplayCorners {
            left: Some(DUO_HINGE_CORNER),
            right: Some(DUO_CORNER),
        },
        Some(_) => DisplayCorners {
            left: Some(DUO_CORNER),
            right: Some(DUO_HINGE_CORNER),
        },
        None if width < DUO_SPLIT => DisplayCorners {
            left: Some(DUO_CORNER),
            right: None,
        },
        None => none,
    }
}

/// What holds the tools of a screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A compact screen narrower than `RAIL_FROM`: the floating card of
    /// rows at the bottom.
    Row,
    /// A compact screen from `RAIL_FROM`: the rail at the right inset.
    Rail,
    /// A wider screen, with no compact layout.
    Regular,
}

impl Form {
    /// The form of a screen `width` points wide.
    pub fn of(width: f32) -> Form {
        match WidthClass::of(width) {
            WidthClass::Compact if width < RAIL_FROM => Form::Row,
            WidthClass::Compact => Form::Rail,
            _ => Form::Regular,
        }
    }
}

/// The lines of a screen that the floating cards of the compact layout
/// keep to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub screen: Rect,
    pub bands: Bands,
    pub form: Form,
    /// The corners of the display at the bottom of the screen.
    pub corners: DisplayCorners,
    /// The space from the floating card of the rows, the rail, and the
    /// sheet to the side edges and the bottom edge of the screen. A bottom
    /// corner of such a card is concentric with the corner of the display.
    pub inset: f32,
    /// The left edge of the cards. Beside the rail, it is at `inset`.
    pub left: f32,
    /// The right edge of the cards of the top row and of the rows.
    pub right: f32,
    /// The top of the top row.
    pub top: f32,
    /// The top of the bottom band.
    pub bottom: f32,
    /// The bottom of the floating cards. It can be in the bottom band.
    pub card_bottom: f32,
    /// The controls of the floating cards stay above this line.
    pub floor: f32,
    /// The cells of the rows and of the rail end on this line: the line of
    /// the bottom band, and at least `BAR_CELL_INSET` above the bottom of
    /// the card.
    pub cells_end: f32,
    /// The column of the rail, at the right inset.
    pub rail_left: f32,
    pub rail_right: f32,
}

/// The places of the sheet of a compact screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Detents {
    /// The smallest offset is minus this distance. At that offset, the
    /// sheet has the full height.
    pub rise: f32,
    /// The largest offset. At this offset, the sheet shows its title row
    /// only.
    pub travel: f32,
    /// At this offset, the sheet is the floating card of the rows, or
    /// beside the rail its title row. A sheet that opens rises from it.
    pub closed: f32,
}

/// The state of the sheet for a layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetInput {
    /// A panel is open, so the sheet shows.
    pub open: bool,
    /// The distance that the sheet is pulled down from its half height. A
    /// negative distance pulls it up.
    pub offset: f32,
    /// The cards are glass, and the sheet has room for its grabber.
    pub glass: bool,
    /// A field has the keyboard of the system. The keyboard covers the
    /// rows, and the sheet reaches the bottom.
    pub keyboard: bool,
}

/// The places of the sheet and of the floating card of the rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetPlaces {
    /// The sheet at its present place.
    pub sheet: Option<Rect>,
    /// The footer of the sheet: the rows, from the line above them to the
    /// bottom of the card.
    pub footer: Option<Rect>,
    /// The floating card of the rows with no sheet. A sheet grows up from
    /// it, and the rows keep their place.
    pub bar: Option<Rect>,
    pub detents: Detents,
}

impl Frame {
    pub fn new(screen: Rect, bands: Bands, camera: Option<Rect>, form: Form) -> Frame {
        let rail = form == Form::Rail;
        // The floating cards at the bottom are concentric with the corners
        // of the display. The rows keep the margin of the top row. The rail
        // is a capsule, so its inset is the radius of the display corner
        // less the radius of the capsule. The sheet beside it, the top row,
        // and the cards at the left have the same inset, so the left side
        // is one line.
        let corners = display_corners(screen, camera);
        let largest = [corners.left, corners.right]
            .into_iter()
            .flatten()
            .fold(0.0, f32::max);
        let inset = match rail {
            true => (largest - COLUMN / 2.0).max(MARGIN),
            false => MARGIN,
        };
        let left = screen.left() + bands.left + inset;
        let bottom = screen.bottom() - bands.bottom;
        let card_bottom = screen.bottom() - inset;
        let rail_right = screen.right() - bands.right - inset;
        Frame {
            screen,
            bands,
            form,
            corners,
            inset,
            left,
            right: screen.right() - bands.right - MARGIN,
            top: screen.top() + bands.top + TOP_GAP,
            bottom,
            card_bottom,
            floor: bottom.min(card_bottom),
            cells_end: bottom.min(card_bottom - BAR_CELL_INSET),
            rail_left: rail_right - COLUMN,
            rail_right,
        }
    }

    pub fn row(&self) -> bool {
        self.form == Form::Row
    }

    pub fn rail(&self) -> bool {
        self.form == Form::Rail
    }

    /// The top of the space below the top row: the top of a sheet at its
    /// full height.
    pub fn below_top_row(&self) -> f32 {
        self.top + ROW + GAP
    }

    /// The band of the top row across the screen.
    pub fn row_band(&self) -> Rect {
        Rect::from_x_y_ranges(self.screen.x_range(), self.top..=self.top + ROW)
    }

    /// The highest top of the rail: the top of the top row, or `ROW_GAP`
    /// below a camera region in its column.
    pub fn rail_top(&self, camera: Option<Rect>) -> f32 {
        let band = self.row_band();
        let in_column = |c: &Rect| {
            c.right() > self.rail_left && c.left() < self.rail_right && c.intersects(band)
        };
        match camera.filter(in_column) {
            Some(camera) if self.rail() => self.top.max(camera.bottom() + ROW_GAP),
            _ => self.top,
        }
    }

    /// The end of the cells of the rail, with `COLUMN_INSET` below them.
    pub fn rail_floor(&self) -> f32 {
        (self.cells_end + COLUMN_INSET).min(self.card_bottom)
    }

    /// The rail with contents `height` high: a floating capsule that grows
    /// up from the bottom band, so the cells at its bottom never move.
    /// Below the bottom band, it reaches down to the bottom inset.
    pub fn rail_rect(&self, height: f32) -> Rect {
        Rect::from_min_max(
            pos2(self.rail_left, self.rail_floor() - height),
            pos2(self.rail_right, self.card_bottom),
        )
    }

    /// The top of a sheet at its half height, and not above `full_top`.
    fn half_top(&self, full_top: f32) -> f32 {
        let screen = self.screen;
        match screen.height() < SHORT_SCREEN {
            true => screen.bottom() - screen.height() / 2.0,
            false => screen.bottom() - SHEET_HEIGHT,
        }
        .max(full_top)
    }

    /// The sheet of the row layout and the floating card of the rows, whose
    /// top is `bar_top`. The sheet grows up from the card. It opens at about
    /// half the height of the screen, rises to `full_top`, and its title
    /// row sits on the footer. The keyboard of the system covers the rows,
    /// and a sheet then reaches the bottom of the screen, with no footer.
    pub fn row_sheet(&self, bar_top: f32, full_top: f32, s: SheetInput) -> SheetPlaces {
        let card = Rect::from_min_max(pos2(self.left, bar_top), pos2(self.right, self.card_bottom));
        let (mut footer, mut bar, mut bottom) = (Some(card), Some(card), self.card_bottom);
        if s.keyboard && s.open {
            (footer, bar) = (None, None);
            bottom = self.screen.bottom();
        }
        let top_half = self.half_top(full_top);
        let grabber = if s.glass { GRABBER_SPACE } else { 0.0 };
        let top_title = footer.map_or(self.floor, |f| f.top()) - grabber - ROW;
        let rise = top_half - full_top;
        let travel = (top_title - top_half).max(0.0);
        let closed = bar.map_or(travel, |b| b.top() - top_half);
        let offset = s.offset.clamp(-rise, closed);
        let sheet = s.open.then(|| {
            Rect::from_min_max(pos2(self.left, top_half + offset), pos2(self.right, bottom))
        });
        SheetPlaces {
            sheet,
            footer,
            bar,
            detents: Detents {
                rise,
                travel,
                closed,
            },
        }
    }

    /// The sheet of the rail layout, beside the rail `rail`: from the left
    /// inset to `ROW_GAP` at the left of the rail, on the same bottom line.
    /// It opens at about half the height of the screen, rises to
    /// `full_top`, and goes down to its title row. The keyboard of the
    /// system covers the bottom, and a sheet then reaches the bottom of the
    /// screen.
    pub fn rail_sheet(&self, rail: Rect, full_top: f32, s: SheetInput) -> SheetPlaces {
        let top_half = self.half_top(full_top);
        let grabber = if s.glass { GRABBER_SPACE } else { 0.0 };
        let top_title = self.floor - BAR_PAD - ROW - grabber;
        let rise = top_half - full_top;
        let travel = (top_title - top_half).max(0.0);
        let offset = s.offset.clamp(-rise, travel);
        let bottom = match s.keyboard {
            true => self.screen.bottom(),
            false => self.card_bottom,
        };
        let sheet = s.open.then(|| {
            Rect::from_min_max(
                pos2(self.left, top_half + offset),
                pos2(rail.left() - ROW_GAP, bottom),
            )
        });
        SheetPlaces {
            sheet,
            footer: None,
            bar: None,
            detents: Detents {
                rise,
                travel,
                closed: travel,
            },
        }
    }

    /// The radius of a bottom corner of a floating card at a corner of the
    /// display of radius `display`.
    pub fn bottom_radius(&self, display: Option<f32>) -> f32 {
        bottom_radius(display, self.inset)
    }

    /// The corners of the sheet and of the floating card of the rows.
    pub fn sheet_radius(&self) -> CornerRadius {
        sheet_radius(self.corners, self.inset, self.rail())
    }
}

/// The radius of a bottom corner of a card at `inset` from a corner of the
/// display of radius `display`: concentric with it, and at least the corner
/// at the hinge. A corner away from the display corners has the radius of a
/// card.
pub fn bottom_radius(display: Option<f32>, inset: f32) -> f32 {
    match display {
        Some(r) => (r - inset).max(theme::HINGE_RADIUS),
        None => theme::CARD_RADIUS,
    }
}

/// The corners of the sheet and of the floating card of the rows of a
/// compact screen with `corners` at `inset`. The corner beside the rail has
/// the radius of a card.
pub fn sheet_radius(corners: DisplayCorners, inset: f32, rail: bool) -> CornerRadius {
    let top = theme::CARD_RADIUS;
    let right = match rail {
        true => top,
        false => bottom_radius(corners.right, inset),
    };
    CornerRadius {
        nw: top as u8,
        ne: top as u8,
        sw: bottom_radius(corners.left, inset).round() as u8,
        se: right.round() as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, vec2};

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    fn screen(w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(w, h))
    }

    /// The outer screen of iPhone Duo in portrait.
    fn duo_outer() -> (Rect, Bands, Option<Rect>) {
        let screen = screen(466.0, 678.0);
        let bands = Bands {
            top: 24.0,
            bottom: 34.0,
            left: 0.0,
            right: 84.0,
        };
        let camera = Some(rect(409.0, 9.0, 30.0, 30.0));
        (screen, bands.free_camera_side(screen, camera), camera)
    }

    fn sheet(open: bool, offset: f32) -> SheetInput {
        SheetInput {
            open,
            offset,
            glass: false,
            keyboard: false,
        }
    }

    #[test]
    fn the_form_changes_at_450_and_at_600_points() {
        assert_eq!(Form::of(393.0), Form::Row);
        assert_eq!(Form::of(449.0), Form::Row);
        assert_eq!(Form::of(450.0), Form::Rail);
        assert_eq!(Form::of(599.0), Form::Rail);
        assert_eq!(Form::of(600.0), Form::Regular);
    }

    #[test]
    fn a_side_band_with_a_camera_at_a_top_corner_is_free() {
        let screen = rect(0.0, 0.0, 466.0, 678.0);
        let bands = Bands {
            top: 24.0,
            bottom: 34.0,
            left: 0.0,
            right: 84.0,
        };
        // The outer screen of iPhone Duo in portrait.
        let camera = rect(409.0, 9.0, 30.0, 30.0);
        let free = bands.free_camera_side(screen, Some(camera));
        assert_eq!(
            free,
            Bands {
                right: 0.0,
                ..bands
            }
        );
        assert_eq!(bands.free_camera_side(screen, None), bands);
        // The Dynamic Island of an iPhone in landscape is at the middle of
        // the side band, and the band stays.
        let screen = rect(0.0, 0.0, 852.0, 393.0);
        let bands = Bands {
            left: 59.0,
            right: 59.0,
            ..Bands::MIN
        };
        let island = rect(10.0, 140.0, 37.0, 113.0);
        assert_eq!(bands.free_camera_side(screen, Some(island)), bands);
    }

    #[test]
    fn the_display_corners_are_those_of_a_phone_of_iphone_duo_or_none() {
        let phone = display_corners(screen(393.0, 852.0), None);
        assert_eq!((phone.left, phone.right), (Some(55.0), Some(55.0)));
        let (s, _, camera) = duo_outer();
        let outer = display_corners(s, camera);
        assert_eq!((outer.left, outer.right), (Some(14.0), Some(50.0)));
        let split = display_corners(screen(475.0, 834.0), None);
        assert_eq!((split.left, split.right), (Some(50.0), None));
        let wide = display_corners(screen(520.0, 834.0), None);
        assert_eq!((wide.left, wide.right), (None, None));
        let pad = display_corners(screen(1194.0, 834.0), None);
        assert_eq!((pad.left, pad.right), (None, None));
    }

    #[test]
    fn the_sheet_of_a_phone_grows_up_from_the_card_of_the_rows() {
        let s = screen(393.0, 852.0);
        let bands = Bands {
            top: 59.0,
            bottom: 34.0,
            ..Bands::MIN
        };
        let frame = Frame::new(s, bands, None, Form::Row);
        assert_eq!(frame.inset, MARGIN);
        let full = frame.below_top_row();
        let closed = frame.row_sheet(700.0, full, sheet(false, 0.0));
        let bar = closed.bar.unwrap();
        assert_eq!(
            bar,
            Rect::from_min_max(pos2(16.0, 700.0), pos2(377.0, 836.0))
        );
        assert_eq!(closed.sheet, None);
        // The sheet opens at `SHEET_HEIGHT` from the bottom, rises to below
        // the top row, and goes down to its title row on the card.
        let half = frame.row_sheet(700.0, full, sheet(true, 0.0));
        assert_eq!(half.sheet.unwrap().top(), 852.0 - SHEET_HEIGHT);
        assert_eq!(half.sheet.unwrap().bottom(), bar.bottom());
        assert_eq!(half.footer, Some(bar));
        let d = half.detents;
        assert_eq!(400.0 - d.rise, full);
        assert_eq!(400.0 + d.travel, 700.0 - ROW);
        assert_eq!(400.0 + d.closed, 700.0);
        let low = frame.row_sheet(700.0, full, sheet(true, 1000.0));
        assert_eq!(low.sheet.unwrap().top(), bar.top());
        let high = frame.row_sheet(700.0, full, sheet(true, -1000.0));
        assert_eq!(high.sheet.unwrap().top(), full);
        // The corners of the card are concentric with the display.
        let radius = frame.sheet_radius();
        assert_eq!((radius.sw, radius.se), (39, 39));
        // The keyboard covers the rows, and the sheet reaches the bottom.
        let keys = SheetInput {
            keyboard: true,
            ..sheet(true, 0.0)
        };
        let typing = frame.row_sheet(700.0, full, keys);
        assert_eq!((typing.bar, typing.footer), (None, None));
        assert_eq!(typing.sheet.unwrap().bottom(), 852.0);
    }

    #[test]
    fn the_sheet_of_the_outer_screen_of_iphone_duo_is_beside_the_rail() {
        let (s, bands, camera) = duo_outer();
        let frame = Frame::new(s, bands, camera, Form::Rail);
        assert_eq!(frame.inset, 22.0);
        assert_eq!(frame.rail_right, 444.0);
        // The rail stands below the camera in its column.
        assert_eq!(frame.rail_top(camera), 39.0 + ROW_GAP);
        assert_eq!(frame.rail_top(None), frame.top);
        let rail = frame.rail_rect(100.0);
        assert_eq!(rail.bottom(), 678.0 - 22.0);
        assert_eq!(rail.top(), frame.rail_floor() - 100.0);
        let places = frame.rail_sheet(rail, frame.below_top_row(), sheet(true, 0.0));
        assert_eq!(places.sheet, Some(rect(22.0, 339.0, 358.0, 317.0)));
        assert_eq!(places.detents.closed, places.detents.travel);
        let radius = frame.sheet_radius();
        assert_eq!(radius.sw, theme::HINGE_RADIUS as u8);
        assert_eq!(radius.se, theme::CARD_RADIUS as u8);
        assert_eq!(frame.bottom_radius(frame.corners.right), COLUMN / 2.0);
    }
}
