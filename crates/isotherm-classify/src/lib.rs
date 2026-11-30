//! The climate classes of the result fields. The Köppen-Geiger thresholds
//! are those of Beck et al. (2023).

/// The main Köppen-Geiger groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MainClass {
    /// Tropical.
    A,
    /// Arid. The test needs the precipitation, so `temperature_class` never
    /// gives it, and `classify` does.
    B,
    /// Temperate.
    C,
    /// Cold.
    D,
    /// Polar.
    E,
}

/// The lowest coldest month of group A, in °C.
pub const TROPICAL_COLD_MIN_C: f64 = 18.0;
/// The coldest month of group C is above this, in °C. Group D is at or below it.
pub const TEMPERATE_COLD_MIN_C: f64 = 0.0;
/// The warmest month of groups C and D is above this, in °C. Group E is at or below it.
pub const POLAR_HOT_MAX_C: f64 = 10.0;

/// The main group from the temperatures of the coldest month and of the
/// warmest month, in °C, for a cell that is not arid.
pub fn temperature_class(coldest_month_c: f64, warmest_month_c: f64) -> MainClass {
    if warmest_month_c <= POLAR_HOT_MAX_C {
        MainClass::E
    } else if coldest_month_c >= TROPICAL_COLD_MIN_C {
        MainClass::A
    } else if coldest_month_c > TEMPERATE_COLD_MIN_C {
        MainClass::C
    } else {
        MainClass::D
    }
}

/// A Köppen-Geiger class. The values 1 to 30 are the indices of the maps of
/// Beck et al. (2023). As is a class of the layer only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Class {
    Af = 1,
    Am,
    Aw,
    BWh,
    BWk,
    BSh,
    BSk,
    Csa,
    Csb,
    Csc,
    Cwa,
    Cwb,
    Cwc,
    Cfa,
    Cfb,
    Cfc,
    Dsa,
    Dsb,
    Dsc,
    Dsd,
    Dwa,
    Dwb,
    Dwc,
    Dwd,
    Dfa,
    Dfb,
    Dfc,
    Dfd,
    ET,
    EF,
    As = 31,
}

use Class::*;

/// Code, name, and color of each class, in the order of `Class::ALL`.
const TABLE: [(&str, &str, [u8; 3]); 31] = [
    ("Af", "Tropical rainforest", [0, 0, 255]),
    ("Am", "Tropical monsoon", [0, 120, 255]),
    ("Aw", "Tropical savanna", [70, 170, 250]),
    ("BWh", "Hot desert", [255, 0, 0]),
    ("BWk", "Cold desert", [255, 150, 150]),
    ("BSh", "Hot semi-arid", [245, 165, 0]),
    ("BSk", "Cold semi-arid", [255, 220, 100]),
    ("Csa", "Hot-summer Mediterranean", [255, 255, 0]),
    ("Csb", "Warm-summer Mediterranean", [200, 200, 0]),
    ("Csc", "Cold-summer Mediterranean", [150, 150, 0]),
    ("Cwa", "Monsoon humid subtropical", [150, 255, 150]),
    ("Cwb", "Subtropical highland", [100, 200, 100]),
    ("Cwc", "Cold subtropical highland", [50, 150, 50]),
    ("Cfa", "Humid subtropical", [200, 255, 80]),
    ("Cfb", "Temperate oceanic", [100, 255, 80]),
    ("Cfc", "Subpolar oceanic", [50, 200, 0]),
    ("Dsa", "Dry-summer hot continental", [255, 0, 255]),
    ("Dsb", "Dry-summer warm continental", [200, 0, 200]),
    ("Dsc", "Dry-summer subarctic", [150, 50, 150]),
    ("Dsd", "Dry-summer very cold subarctic", [150, 100, 150]),
    ("Dwa", "Dry-winter hot continental", [170, 175, 255]),
    ("Dwb", "Dry-winter warm continental", [90, 120, 220]),
    ("Dwc", "Dry-winter subarctic", [75, 80, 180]),
    ("Dwd", "Dry-winter very cold subarctic", [50, 0, 135]),
    ("Dfa", "Hot-summer humid continental", [0, 255, 255]),
    ("Dfb", "Warm-summer humid continental", [55, 200, 255]),
    ("Dfc", "Subarctic", [0, 125, 125]),
    ("Dfd", "Extremely cold subarctic", [0, 70, 95]),
    ("ET", "Tundra", [178, 178, 178]),
    ("EF", "Ice cap", [102, 102, 102]),
    ("As", "Tropical dry-summer savanna", [150, 200, 255]),
];

impl Class {
    /// The 30 classes of Beck et al. (2023), in the order of their indices.
    pub const BECK: [Class; 30] = [
        Af, Am, Aw, BWh, BWk, BSh, BSk, Csa, Csb, Csc, Cwa, Cwb, Cwc, Cfa, Cfb, Cfc, Dsa, Dsb, Dsc,
        Dsd, Dwa, Dwb, Dwc, Dwd, Dfa, Dfb, Dfc, Dfd, ET, EF,
    ];

    /// The classes of Beck et al. (2023), then As.
    pub const ALL: [Class; 31] = [
        Af, Am, Aw, BWh, BWk, BSh, BSk, Csa, Csb, Csc, Cwa, Cwb, Cwc, Cfa, Cfb, Cfc, Dsa, Dsb, Dsc,
        Dsd, Dwa, Dwb, Dwc, Dwd, Dfa, Dfb, Dfc, Dfd, ET, EF, As,
    ];

    fn entry(self) -> &'static (&'static str, &'static str, [u8; 3]) {
        &TABLE[self as usize - 1]
    }

    /// The code, for example "Cfb".
    pub fn code(self) -> &'static str {
        self.entry().0
    }

    /// The name, for example "Temperate oceanic".
    pub fn name(self) -> &'static str {
        self.entry().1
    }

    /// The color of the legend of Beck et al. (2023), as sRGB.
    pub fn color(self) -> [u8; 3] {
        self.entry().2
    }

    /// The main group.
    pub fn main(self) -> MainClass {
        match self.code().as_bytes()[0] {
            b'A' => MainClass::A,
            b'B' => MainClass::B,
            b'C' => MainClass::C,
            b'D' => MainClass::D,
            _ => MainClass::E,
        }
    }

    /// The class that the score compares: As counts as Aw.
    pub fn scored(self) -> Class {
        if self == As { Aw } else { self }
    }

    /// The index of Beck et al. (2023), 1 to 30. As gives the index of Aw.
    pub fn beck_index(self) -> u8 {
        self.scored() as u8
    }

    /// The class of an index of Beck et al. (2023).
    pub fn from_beck_index(i: u8) -> Option<Class> {
        Class::BECK.get(usize::from(i).checked_sub(1)?).copied()
    }
}

/// The days of each month of a year of 365 days.
const MONTH_DAYS: [f64; 12] = [
    31.0, 28.0, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0,
];

/// The class from the monthly mean temperature in °C and the monthly
/// precipitation in mm per month. Month 0 is January, or the first month of
/// the model year.
pub fn classify(t_c: &[f64; 12], p_mm: &[f64; 12]) -> Class {
    let mat = t_c.iter().sum::<f64>() / 12.0;
    let map: f64 = p_mm.iter().sum();
    let t_hot = t_c.iter().copied().fold(f64::MIN, f64::max);
    let t_cold = t_c.iter().copied().fold(f64::MAX, f64::min);
    let t_mon10 = t_c.iter().filter(|&&t| t > 10.0).count();
    let p_dry = p_mm.iter().copied().fold(f64::MAX, f64::min);

    // April to September against October to March.
    let is_amjjas = |m: usize| (3..9).contains(&m);
    let t_amjjas: f64 = (0..12).filter(|&m| is_amjjas(m)).map(|m| t_c[m]).sum();
    let summer_is_amjjas = t_amjjas >= mat * 12.0 - t_amjjas;
    let in_summer = |m: usize| is_amjjas(m) == summer_is_amjjas;
    let half = |summer: bool| {
        (0..12)
            .filter(move |&m| in_summer(m) == summer)
            .map(|m| p_mm[m])
    };
    let p_summer: f64 = half(true).sum();
    let p_winter: f64 = half(false).sum();
    let p_sdry = half(true).fold(f64::MAX, f64::min);
    let p_swet = half(true).fold(f64::MIN, f64::max);
    let p_wdry = half(false).fold(f64::MAX, f64::min);
    let p_wwet = half(false).fold(f64::MIN, f64::max);

    let p_th = if p_winter > 0.7 * map {
        2.0 * mat
    } else if p_summer > 0.7 * map {
        2.0 * mat + 28.0
    } else {
        2.0 * mat + 14.0
    };

    if map < 10.0 * p_th {
        let desert = map < 5.0 * p_th;
        let hot = mat >= 18.0;
        return match (desert, hot) {
            (true, true) => BWh,
            (true, false) => BWk,
            (false, true) => BSh,
            (false, false) => BSk,
        };
    }

    match temperature_class(t_cold, t_hot) {
        MainClass::A => {
            if p_dry >= 60.0 {
                Af
            } else if p_dry >= 100.0 - map / 25.0 {
                Am
            } else if p_sdry < p_wdry {
                As
            } else {
                Aw
            }
        }
        MainClass::E => {
            if t_hot > 0.0 {
                ET
            } else {
                EF
            }
        }
        group => {
            let s = p_sdry < 40.0 && p_sdry < p_wwet / 3.0;
            let w = p_wdry < p_swet / 10.0;
            // A cell that meets both takes the season with the less rain as the dry one.
            let second = match (s, w) {
                (true, true) if p_summer > p_winter => 1,
                (true, _) => 0,
                (false, true) => 1,
                (false, false) => 2,
            };
            let third = if t_hot >= 22.0 {
                0
            } else if t_mon10 >= 4 {
                1
            } else if group == MainClass::D && t_cold < -38.0 {
                3
            } else {
                2
            };
            let first = if group == MainClass::C { Csa } else { Dsa };
            let step = if group == MainClass::C { 3 } else { 4 };
            Class::ALL[first as usize - 1 + second * step + third]
        }
    }
}

/// `classify` with the precipitation in mm per day, as the mean of each
/// month of a year of 365 days.
pub fn classify_daily(t_c: &[f32; 12], p_mm_day: &[f32; 12]) -> Class {
    let t = t_c.map(f64::from);
    let p = std::array::from_fn(|m| f64::from(p_mm_day[m]) * MONTH_DAYS[m]);
    classify(&t, &p)
}

/// The agreement of two class maps, weighted by area.
#[derive(Clone, Debug, PartialEq)]
pub struct Agreement {
    /// Share of the weight with the same main group.
    pub main: f64,
    /// Share of the weight with the same scored class.
    pub full: f64,
    /// Weight of the cells that both maps classify.
    pub weight: f64,
    /// (reference, model, share of the weight of the reference class), for
    /// scored classes, sorted by weight with the largest first.
    pub confusion: Vec<(Class, Class, f64)>,
}

/// The area-weighted agreement of the scored classes of a model and of a
/// reference. A cell where either is `None` does not count. `main` compares
/// `Class::main`, and `full` compares `Class::scored`.
pub fn agreement(
    model: &[Option<Class>],
    reference: &[Option<Class>],
    weights: &[f64],
) -> Agreement {
    let mut pairs = std::collections::BTreeMap::<(Class, Class), f64>::new();
    let mut class_weight = std::collections::BTreeMap::<Class, f64>::new();
    let (mut weight, mut main, mut full) = (0.0, 0.0, 0.0);
    for ((m, r), &w) in model.iter().zip(reference).zip(weights) {
        let (Some(m), Some(r)) = (m, r) else { continue };
        let (m, r) = (m.scored(), r.scored());
        weight += w;
        if m.main() == r.main() {
            main += w;
        }
        if m == r {
            full += w;
        }
        *pairs.entry((r, m)).or_default() += w;
        *class_weight.entry(r).or_default() += w;
    }
    let mut sorted: Vec<_> = pairs.into_iter().collect();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
    let share = |part: f64, whole: f64| if whole > 0.0 { part / whole } else { 0.0 };
    Agreement {
        main: share(main, weight),
        full: share(full, weight),
        weight,
        confusion: sorted
            .into_iter()
            .map(|((r, m), w)| (r, m, share(w, class_weight[&r])))
            .collect(),
    }
}

/// Lines like "18 % of BWh cells are Aw", one for each pair of different
/// classes whose share is at least `min_share`, in the order of `confusion`.
pub fn confusion_lines(a: &Agreement, min_share: f64) -> Vec<String> {
    a.confusion
        .iter()
        .filter(|&&(r, m, share)| r != m && share >= min_share)
        .map(|&(r, m, share)| {
            format!(
                "{:.0} % of {} cells are {}",
                share * 100.0,
                r.code(),
                m.code()
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_follow_the_thresholds() {
        assert_eq!(temperature_class(25.0, 28.0), MainClass::A);
        assert_eq!(temperature_class(18.0, 28.0), MainClass::A);
        assert_eq!(temperature_class(17.9, 28.0), MainClass::C);
        assert_eq!(temperature_class(0.1, 20.0), MainClass::C);
        assert_eq!(temperature_class(0.0, 20.0), MainClass::D);
        assert_eq!(temperature_class(-30.0, 10.1), MainClass::D);
        assert_eq!(temperature_class(-30.0, 10.0), MainClass::E);
        assert_eq!(temperature_class(-40.0, -5.0), MainClass::E);
    }
}
