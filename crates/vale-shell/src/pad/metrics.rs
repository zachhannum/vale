//! The sizes that each screen of the pad layout uses. All sizes are in
//! points.

/// The padding of a bar, a strip, and a segmented list.
pub const PAD: f32 = 4.0;
/// The smallest side of a control.
pub const TOUCH: f32 = 44.0;
/// The height of the top row and of the title row of a panel.
pub const ROW: f32 = TOUCH + 2.0 * PAD;
/// The smallest side of a control in the desktop layout.
pub const DESK_TOUCH: f32 = 30.0;

/// The sizes of the controls: for a finger or for a pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    /// The iPad layout.
    #[default]
    Pad,
    /// The desktop layout.
    Desk,
}

thread_local! {
    static DENSITY: std::cell::Cell<Density> = const { std::cell::Cell::new(Density::Pad) };
}

/// Sets the density of the controls on the thread that draws.
pub fn set_density(density: Density) {
    DENSITY.with(|d| d.set(density));
}

pub fn density() -> Density {
    DENSITY.with(std::cell::Cell::get)
}

/// The smallest side of a control at the density.
pub fn touch() -> f32 {
    match density() {
        Density::Pad => TOUCH,
        Density::Desk => DESK_TOUCH,
    }
}

/// The height of a row of a list or a form at the density.
pub fn row() -> f32 {
    touch()
}

/// The time that a finger holds a control before a long press, in seconds.
pub const HOLD_TIME: f64 = 0.4;
/// The largest distance that a finger moves during a long press, in points.
pub const HOLD_SLOP: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidthClass {
    /// 1,000 points or more. The globe and the page fit beside the dock.
    Wide,
    /// From 600 points. The dock floats over the canvas.
    Medium,
    /// Less than 600 points. The workspace switch is a menu button, and a
    /// panel is a sheet.
    Compact,
}

impl WidthClass {
    pub fn of(width: f32) -> WidthClass {
        if width >= 1000.0 {
            WidthClass::Wide
        } else if width >= 600.0 {
            WidthClass::Medium
        } else {
            WidthClass::Compact
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_classes_change_at_1000_and_at_600_points() {
        assert_eq!(WidthClass::of(1194.0), WidthClass::Wide);
        assert_eq!(WidthClass::of(1000.0), WidthClass::Wide);
        assert_eq!(WidthClass::of(999.0), WidthClass::Medium);
        assert_eq!(WidthClass::of(600.0), WidthClass::Medium);
        assert_eq!(WidthClass::of(599.0), WidthClass::Compact);
    }

    #[test]
    fn a_control_is_44_points_on_the_pad_and_30_on_the_desk() {
        assert_eq!((touch(), row()), (44.0, 44.0));
        set_density(Density::Desk);
        assert_eq!((touch(), row()), (30.0, 30.0));
        set_density(Density::Pad);
        assert_eq!(touch(), TOUCH);
    }
}
