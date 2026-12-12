//! The colors and the text sizes of the iPad layout.

use eframe::egui::{self, Color32, FontId};

use super::metrics::{Density, density, touch};

pub const CANVAS: Color32 = Color32::from_rgb(15, 17, 19);
/// The globe below the raster layers of the world.
pub const GROUND: Color32 = Color32::from_rgb(64, 70, 79);
pub const TEXT: Color32 = Color32::from_rgb(231, 233, 236);
/// The color of a secondary text and of an icon that is not active. Over
/// the glass of a white canvas, it has a contrast of 4.5 to 1.
pub const MUTE: Color32 = Color32::from_rgb(216, 220, 226);
/// The color of a text that warns. Over the glass of a white canvas, it has
/// a contrast of 4.5 to 1.
pub const WARN: Color32 = Color32::from_rgb(250, 216, 152);
/// The accent color: the system blue of iOS in dark mode, on iOS.
#[cfg(target_os = "ios")]
pub const ACCENT: Color32 = Color32::from_rgb(10, 132, 255);
#[cfg(not(target_os = "ios"))]
pub const ACCENT: Color32 = Color32::from_rgb(69, 196, 168);
/// The outline of a selection on the canvas. The gray shows on a dark canvas
/// and on a light canvas.
pub const OUTLINE: Color32 = Color32::from_rgb(160, 166, 174);
/// A light accent color, for the lens of a slider knob.
#[cfg(target_os = "ios")]
pub const ACCENT_LIT: Color32 = Color32::from_rgb(100, 180, 255);
#[cfg(not(target_os = "ios"))]
pub const ACCENT_LIT: Color32 = Color32::from_rgb(110, 226, 200);
/// The color of a text or an icon on the accent color.
#[cfg(target_os = "ios")]
pub const ON_ACCENT: Color32 = Color32::WHITE;
#[cfg(not(target_os = "ios"))]
pub const ON_ACCENT: Color32 = CANVAS;
/// The corner radius of a card, a menu, a popover, a sheet, and the dock. A
/// card with a short side under two times this radius is a capsule.
pub const CARD_RADIUS: f32 = 28.0;
/// The corner radius of a sheet at the hinge edge of the outer screen of
/// iPhone Duo, where the corners of the display are almost square.
pub const HINGE_RADIUS: f32 = 6.0;
/// The corner radius of a glass sheet: the radius of the corners of the
/// display of a phone, less the inset of the sheet.
pub const SHEET_GLASS_RADIUS: f32 = 47.0;
/// The opacity of the icon of a tool cell that is off. A cell on glass
/// needs more than `OFF` to read.
pub const CELL_OFF: f32 = 0.45;
/// The space between the edge of a card and the highlight of a row or a
/// control in its first or last row.
pub const ROW_INSET: f32 = 8.0;
/// The corner radius of the highlight of a row. It is concentric with the
/// corners of the card, `ROW_INSET` inside it.
pub const ROW_RADIUS: f32 = CARD_RADIUS - ROW_INSET;
/// The corner radius of a large block in a panel or a menu, such as a tile.
pub const TILE_RADIUS: f32 = 16.0;
/// The corner radius of a small swatch or preview.
pub const SMALL_RADIUS: f32 = 6.0;
/// The opacity of a control that does nothing yet.
pub const OFF: f32 = 0.35;

/// The corner radius of a capsule in `rect`: half its short side.
pub fn capsule(rect: egui::Rect) -> f32 {
    rect.width().min(rect.height()).max(0.0) / 2.0
}

/// The corner radius of a row highlight in `rect`, up to a capsule.
pub fn row_radius(rect: egui::Rect) -> f32 {
    ROW_RADIUS.min(capsule(rect))
}

/// The corner radius of a shape `inset` inside a shape of radius `outer`,
/// so that the two are concentric.
pub fn inner_radius(outer: f32, inset: f32) -> f32 {
    (outer - inset).max(0.0)
}

/// The set of colors of the UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Palette {
    /// The colors of the iPad layout.
    #[default]
    Pad,
    /// The dark theme of the desktop layout: a warm gray, with a sage
    /// accent.
    Stone,
    /// The light theme of the desktop layout: a warm off-white, with an ink
    /// accent.
    Fog,
}

impl Palette {
    /// True for a palette with light text on a dark ground.
    pub fn is_dark(self) -> bool {
        self != Palette::Fog
    }

    /// The band of grey that the glass maps the canvas into: its floor and
    /// its range.
    pub fn tone(self) -> [f32; 2] {
        match self {
            Palette::Fog => crate::backdrop::LIGHT_TONE,
            _ => crate::backdrop::DARK_TONE,
        }
    }
}

thread_local! {
    static PALETTE: std::cell::Cell<Palette> = const { std::cell::Cell::new(Palette::Pad) };
}

/// Sets the palette of the UI on the thread that draws, and the band of
/// grey of the glass.
pub fn set_palette(palette: Palette) {
    PALETTE.with(|p| p.set(palette));
    crate::backdrop::set_tone(palette.tone());
}

pub fn palette() -> Palette {
    PALETTE.with(std::cell::Cell::get)
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// A color of the palette: the value of `Pad`, `Stone`, and `Fog`.
fn pick3(pad: Color32, stone: Color32, fog: Color32) -> Color32 {
    match palette() {
        Palette::Pad => pad,
        Palette::Stone => stone,
        Palette::Fog => fog,
    }
}

/// The color behind the globe and the pages.
pub fn canvas() -> Color32 {
    pick3(CANVAS, rgb(0x121210), rgb(0xd9d8d4))
}

/// The globe below the raster layers of the world.
pub fn ground() -> Color32 {
    pick3(GROUND, rgb(0x3a3934), rgb(0xc6c4bf))
}

/// The color of a text.
pub fn text_color() -> Color32 {
    pick3(TEXT, rgb(0xe8e7e2), rgb(0x1a1a1a))
}

/// The knob of a slider.
pub fn knob() -> Color32 {
    pick3(TEXT, Color32::WHITE, Color32::WHITE)
}

/// The color of a secondary text and of an icon that is not active.
pub fn mute() -> Color32 {
    pick3(MUTE, rgb(0x9d9c94), rgb(0x6e6c68))
}

/// The color of a text that warns.
pub fn warn() -> Color32 {
    pick3(WARN, WARN, rgb(0x8a5a00))
}

pub fn accent() -> Color32 {
    pick3(ACCENT, rgb(0xa3b59c), rgb(0x2a2a2a))
}

/// A light accent color, for the lens of a slider knob.
pub fn accent_lit() -> Color32 {
    pick3(ACCENT_LIT, rgb(0xb6c6af), rgb(0x1a1a1a))
}

/// The color of a text or an icon on the accent color.
pub fn on_accent() -> Color32 {
    pick3(ON_ACCENT, rgb(0x121610), Color32::WHITE)
}

/// The outline of a selection on the canvas.
pub fn outline() -> Color32 {
    pick3(OUTLINE, rgb(0x9d9c94), rgb(0x6e6c68))
}

/// The fill of a card with no glass.
pub fn card() -> Color32 {
    pick3(
        Color32::from_rgba_unmultiplied(26, 29, 33, 228),
        Color32::from_rgba_unmultiplied(0x1d, 0x1d, 0x1a, 240),
        Color32::from_rgba_unmultiplied(0xf5, 0xf4, 0xf1, 240),
    )
}

/// A color near the look of a glass card.
pub fn glass_tone() -> Color32 {
    pick3(
        Color32::from_rgba_unmultiplied(58, 60, 64, 236),
        Color32::from_rgba_unmultiplied(0x2a, 0x2a, 0x26, 236),
        Color32::from_rgba_unmultiplied(0xfa, 0xfa, 0xf7, 236),
    )
}

/// The fill of a card of glass. The glass dims the canvas itself, so the
/// card has no fill.
pub fn glass() -> Color32 {
    Color32::TRANSPARENT
}

/// The fill of a menu that opens over a card. It is opaque and lighter
/// than the card.
pub fn menu() -> Color32 {
    card().to_opaque().blend(raise())
}

/// The fill of a selected control.
pub fn raise() -> Color32 {
    pick3(
        Color32::from_white_alpha(33),
        Color32::from_rgba_unmultiplied(255, 255, 240, 20),
        Color32::from_black_alpha(15),
    )
}

/// The fill of a field and of a group in a dock of the desktop layout, and
/// of its active tab.
pub fn field() -> Color32 {
    pick3(raise(), rgb(0x272723), rgb(0xeae9e5))
}

/// The thin edge of a dock and of the glass of the desktop layout.
pub fn rim() -> Color32 {
    pick3(
        Color32::from_white_alpha(41),
        Color32::from_rgba_unmultiplied(255, 255, 245, 56),
        Color32::from_black_alpha(15),
    )
}

/// The color of a text that is not active, such as a tab in the back.
pub fn faint() -> Color32 {
    pick3(MUTE, rgb(0x6b6a63), rgb(0xa3a19c))
}

/// The fill of a picked row and of a control that is on.
pub fn pick() -> Color32 {
    pick3(
        Color32::from_white_alpha(56),
        Color32::from_rgba_unmultiplied(0xa3, 0xb5, 0x9c, 66),
        Color32::from_rgba_unmultiplied(40, 60, 35, 26),
    )
}

/// The outline and the fill of a box that a drag draws on the canvas.
pub fn marquee() -> (egui::Stroke, Color32) {
    (
        egui::Stroke::new(1.5, outline()),
        outline().gamma_multiply(0.18),
    )
}

pub fn track() -> Color32 {
    pick3(Color32::from_black_alpha(102), rgb(0x3a3934), rgb(0xd4d3ce))
}

/// The fill of a track of glass. It is lighter than `track`, so the glass
/// shows.
pub fn glass_track() -> Color32 {
    pick3(
        Color32::from_black_alpha(40),
        Color32::from_black_alpha(40),
        Color32::from_black_alpha(20),
    )
}

pub fn divider() -> Color32 {
    pick3(
        Color32::from_white_alpha(41),
        Color32::from_rgba_unmultiplied(255, 255, 240, 18),
        Color32::from_black_alpha(18),
    )
}

pub fn shadow() -> egui::Shadow {
    let (offset, blur, alpha) = match palette() {
        Palette::Pad => (4, 20, 89),
        Palette::Stone => (10, 30, 102),
        Palette::Fog => (8, 26, 26),
    };
    egui::Shadow {
        offset: [0, offset],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    }
}

thread_local! {
    static TEXT_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// The smallest text size in points.
const MIN_TEXT: f32 = 9.0;

/// Sets the factor of the text size setting of the system. The UI reads it
/// on the thread that draws.
pub fn set_text_scale(scale: f32) {
    TEXT_SCALE.with(|s| s.set(scale));
}

pub fn text_scale() -> f32 {
    TEXT_SCALE.with(std::cell::Cell::get)
}

/// A text size in points at the text size setting, to half a point.
pub fn text(size: f32) -> f32 {
    ((size * text_scale() * 2.0).round() / 2.0).max(MIN_TEXT.min(size))
}

/// A proportional font of `size` points at the text size setting.
pub fn font(size: f32) -> FontId {
    FontId::proportional(text(size))
}

/// A monospace font of `size` points at the text size setting.
/// The desktop layout has no monospace font: its numbers are in the font
/// of the UI.
pub fn mono_font(size: f32) -> FontId {
    match density() {
        Density::Pad => FontId::monospace(text(size)),
        Density::Desk => font(size),
    }
}

/// A size of the iPad layout, or of the desktop layout.
fn sized(pad: f32, desk: f32) -> f32 {
    match density() {
        Density::Pad => pad,
        Density::Desk => desk,
    }
}

pub fn body() -> FontId {
    font(sized(15.0, 12.5))
}

pub fn title() -> FontId {
    font(sized(16.0, 13.0))
}

/// The family of the medium weight of the font of the UI.
const MEDIUM: &str = "Ubuntu-Medium";

/// Adds the medium weight to the fonts of `ctx`. The weight is ready from
/// the next pass.
pub fn add_fonts(ctx: &egui::Context) {
    let data = include_bytes!("../../../../assets/fonts/Ubuntu-Medium.ttf");
    insert_font(ctx, MEDIUM, data, egui::FontFamily::Name(MEDIUM.into()));
    if density() == Density::Desk {
        add_desk_fonts(ctx);
    }
}

/// The font of the desktop layout, Instrument Sans: the regular weight is
/// the first proportional font, and the medium and the semibold weights
/// are named families.
fn add_desk_fonts(ctx: &egui::Context) {
    let regular = include_bytes!("../../../../assets/fonts/InstrumentSans-Regular.ttf");
    let medium = include_bytes!("../../../../assets/fonts/InstrumentSans-Medium.ttf");
    let semibold = include_bytes!("../../../../assets/fonts/InstrumentSans-SemiBold.ttf");
    insert_font(ctx, DESK, regular, egui::FontFamily::Proportional);
    insert_font(
        ctx,
        DESK_MEDIUM,
        medium,
        egui::FontFamily::Name(DESK_MEDIUM.into()),
    );
    insert_font(
        ctx,
        DESK_SEMIBOLD,
        semibold,
        egui::FontFamily::Name(DESK_SEMIBOLD.into()),
    );
}

fn insert_font(ctx: &egui::Context, name: &str, data: &'static [u8], family: egui::FontFamily) {
    ctx.add_font(egui::epaint::text::FontInsert {
        name: name.to_owned(),
        data: egui::FontData::from_static(data),
        families: vec![egui::epaint::text::InsertFontFamily {
            family,
            priority: egui::epaint::text::FontPriority::Highest,
        }],
    });
}

const DESK: &str = "InstrumentSans";
const DESK_MEDIUM: &str = "InstrumentSans-Medium";
const DESK_SEMIBOLD: &str = "InstrumentSans-SemiBold";

/// A font of `size` points in the named family, or in the proportional
/// family before the named family is ready.
fn named(ctx: &egui::Context, name: &str, size: f32) -> FontId {
    let family = egui::FontFamily::Name(name.into());
    match ctx.fonts(|f| f.families().contains(&family)) {
        true => FontId::new(text(size), family),
        false => font(size),
    }
}

/// A font of `size` points in the medium weight.
pub fn medium(ctx: &egui::Context, size: f32) -> FontId {
    match density() {
        Density::Pad => named(ctx, MEDIUM, size),
        Density::Desk => named(ctx, DESK_MEDIUM, size),
    }
}

/// A font of `size` points in the semibold weight. The iPad layout has the
/// medium weight.
pub fn semibold(ctx: &egui::Context, size: f32) -> FontId {
    match density() {
        Density::Pad => named(ctx, MEDIUM, size),
        Density::Desk => named(ctx, DESK_SEMIBOLD, size),
    }
}

/// The font of a heading in a panel: the title size in the medium weight,
/// or in the light weight before the medium weight is ready.
pub fn heading(ctx: &egui::Context) -> FontId {
    semibold(ctx, sized(16.0, 13.0))
}

/// The font of a hint next to a name.
pub fn hint() -> FontId {
    font(sized(13.0, 11.0))
}

pub fn small() -> FontId {
    font(10.0)
}

pub fn mono() -> FontId {
    mono_font(12.0)
}

/// Sets the style of the egui widgets in a panel.
pub fn apply(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    style.visuals = match palette().is_dark() {
        true => egui::Visuals::dark(),
        false => egui::Visuals::light(),
    };
    style.spacing.interact_size = egui::vec2(touch(), touch());
    style.spacing.button_padding = egui::vec2(14.0, 12.0);
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.icon_width = 24.0;
    style.spacing.slider_width = 140.0;
    style.visuals.override_text_color = Some(text_color());
    for (text_style, font) in &mut style.text_styles {
        font.size = text(match text_style {
            egui::TextStyle::Heading => 16.0,
            egui::TextStyle::Small => 12.0,
            egui::TextStyle::Monospace => 12.0,
            _ => 15.0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_text_stays_readable_at_the_smallest_size() {
        set_text_scale(14.0 / 17.0);
        assert_eq!(small().size, 9.0);
        assert_eq!(body().size, 12.5);
        set_text_scale(1.0);
        assert_eq!(small().size, 10.0);
    }

    #[test]
    fn the_pad_palette_has_the_colors_of_the_consts() {
        set_palette(Palette::Pad);
        assert_eq!(canvas(), CANVAS);
        assert_eq!(ground(), GROUND);
        assert_eq!(text_color(), TEXT);
        assert_eq!(mute(), MUTE);
        assert_eq!(warn(), WARN);
        assert_eq!(accent(), ACCENT);
        assert_eq!(accent_lit(), ACCENT_LIT);
        assert_eq!(on_accent(), ON_ACCENT);
        assert_eq!(outline(), OUTLINE);
        assert_eq!(card(), Color32::from_rgba_unmultiplied(26, 29, 33, 228));
        assert_eq!(
            glass_tone(),
            Color32::from_rgba_unmultiplied(58, 60, 64, 236)
        );
        assert_eq!(raise(), Color32::from_white_alpha(33));
        assert_eq!(pick(), Color32::from_white_alpha(56));
        assert_eq!(track(), Color32::from_black_alpha(102));
        assert_eq!(glass_track(), Color32::from_black_alpha(40));
        assert_eq!(divider(), Color32::from_white_alpha(41));
        assert_eq!(shadow().offset, [0, 4]);
        assert_eq!(shadow().blur, 20);
        assert_eq!(shadow().color, Color32::from_black_alpha(89));
        assert_eq!(Palette::Pad.tone(), [0.16, 0.19]);
        assert!(Palette::Pad.is_dark());
    }

    #[test]
    fn stone_and_fog_have_the_colors_of_the_mockups() {
        set_palette(Palette::Stone);
        assert_eq!(canvas(), Color32::from_rgb(0x12, 0x12, 0x10));
        assert_eq!(text_color(), Color32::from_rgb(0xe8, 0xe7, 0xe2));
        assert_eq!(mute(), Color32::from_rgb(0x9d, 0x9c, 0x94));
        assert_eq!(accent(), Color32::from_rgb(0xa3, 0xb5, 0x9c));
        assert_eq!(on_accent(), Color32::from_rgb(0x12, 0x16, 0x10));
        assert_eq!(Palette::Stone.tone(), [0.16, 0.19]);
        set_palette(Palette::Fog);
        assert_eq!(canvas(), Color32::from_rgb(0xd9, 0xd8, 0xd4));
        assert_eq!(text_color(), Color32::from_rgb(0x1a, 0x1a, 0x1a));
        assert_eq!(mute(), Color32::from_rgb(0x6e, 0x6c, 0x68));
        assert_eq!(accent(), Color32::from_rgb(0x2a, 0x2a, 0x2a));
        assert_eq!(on_accent(), Color32::WHITE);
        assert_eq!(Palette::Fog.tone(), [0.82, 0.14]);
        assert!(!Palette::Fog.is_dark());
        set_palette(Palette::Pad);
    }
}
