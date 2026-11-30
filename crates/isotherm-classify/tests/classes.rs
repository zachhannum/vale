use isotherm_classify::{
    Class, Class::*, MainClass, agreement, classify, classify_daily, confusion_lines,
};

/// October to March gets `winter`, April to September gets `summer`.
fn halves(winter: f64, summer: f64) -> [f64; 12] {
    std::array::from_fn(|m| if (3..9).contains(&m) { summer } else { winter })
}

fn flat(v: f64) -> [f64; 12] {
    [v; 12]
}

/// Winter months at `winter`, then the six months from April at `summer`.
fn with_summer(winter: f64, summer: [f64; 6]) -> [f64; 12] {
    let mut t = flat(winter);
    t[3..9].copy_from_slice(&summer);
    t
}

/// One month (January) at `dry`, the other eleven share `rest` mm.
fn one_dry(dry: f64, rest: f64) -> [f64; 12] {
    let mut p = flat(rest / 11.0);
    p[0] = dry;
    p
}

/// Three summer months above 10 °C, none at or above 22 °C.
fn short_summer(winter: f64) -> [f64; 12] {
    with_summer(winter, [12.0, 12.0, 12.0, 5.0, 5.0, 5.0])
}

#[test]
fn each_class_from_hand_made_months() {
    let dry_summer = halves(100.0, 10.0);
    let dry_winter = halves(5.0, 200.0);
    let wet = flat(80.0);
    let cases: [(Class, [f64; 12], [f64; 12]); 31] = [
        (Af, flat(26.0), flat(100.0)),
        (Am, flat(26.0), halves(30.0, 300.0)),
        (Aw, flat(26.0), halves(5.0, 200.0)),
        (BWh, flat(25.0), flat(1.0)),
        (BWk, halves(0.0, 20.0), flat(1.0)),
        (BSh, flat(25.0), flat(30.0)),
        (BSk, flat(10.0), flat(15.0)),
        (Csa, halves(5.0, 25.0), dry_summer),
        (Csb, halves(5.0, 18.0), dry_summer),
        (Csc, short_summer(2.0), dry_summer),
        (Cwa, halves(5.0, 25.0), dry_winter),
        (Cwb, halves(5.0, 18.0), dry_winter),
        (Cwc, short_summer(2.0), dry_winter),
        (Cfa, halves(5.0, 25.0), wet),
        (Cfb, halves(5.0, 18.0), wet),
        (Cfc, short_summer(2.0), wet),
        (Dsa, halves(-10.0, 25.0), dry_summer),
        (Dsb, halves(-10.0, 18.0), dry_summer),
        (Dsc, short_summer(-10.0), dry_summer),
        (Dsd, short_summer(-40.0), dry_summer),
        (Dwa, halves(-10.0, 25.0), dry_winter),
        (Dwb, halves(-10.0, 18.0), dry_winter),
        (Dwc, short_summer(-10.0), dry_winter),
        (Dwd, short_summer(-40.0), dry_winter),
        (Dfa, halves(-10.0, 25.0), wet),
        (Dfb, halves(-10.0, 18.0), wet),
        (Dfc, short_summer(-10.0), wet),
        (Dfd, short_summer(-40.0), wet),
        (ET, flat(5.0), flat(50.0)),
        (EF, flat(-10.0), flat(20.0)),
        (As, halves(25.0, 27.0), halves(200.0, 5.0)),
    ];
    for (class, t, p) in cases {
        assert_eq!(classify(&t, &p), class, "{}", class.code());
    }
}

#[test]
fn coldest_month_18_c_bounds_a() {
    assert_eq!(classify(&halves(18.0, 26.0), &flat(100.0)), Af);
    assert_eq!(classify(&halves(17.9, 26.0), &flat(100.0)), Cfa);
}

#[test]
fn coldest_month_0_c_bounds_c_and_d() {
    assert_eq!(classify(&halves(0.1, 25.0), &flat(80.0)), Cfa);
    assert_eq!(classify(&halves(0.0, 25.0), &flat(80.0)), Dfa);
}

#[test]
fn warmest_month_10_c_bounds_e() {
    assert_eq!(classify(&halves(-5.0, 10.1), &flat(80.0)), Dfb);
    assert_eq!(classify(&halves(-5.0, 10.0), &flat(80.0)), ET);
}

#[test]
fn warmest_month_0_c_bounds_ef() {
    assert_eq!(classify(&flat(0.1), &flat(20.0)), ET);
    assert_eq!(classify(&flat(0.0), &flat(20.0)), EF);
}

// At 20 °C with even rain, P_th is 54 mm.
#[test]
fn ten_times_p_th_bounds_b() {
    assert_eq!(classify(&flat(20.0), &flat(45.0)), Aw);
    assert_eq!(classify(&flat(20.0), &flat(44.9)), BSh);
}

#[test]
fn five_times_p_th_bounds_bw() {
    assert_eq!(classify(&flat(20.0), &flat(22.5)), BSh);
    assert_eq!(classify(&flat(20.0), &flat(22.4)), BWh);
}

/// 450 mm a year, with `winter_share` of it from October to March.
fn winter_share(share: f64) -> [f64; 12] {
    halves(450.0 * share / 6.0, 450.0 * (1.0 - share) / 6.0)
}

// At 20 °C, 450 mm is arid with P_th = 54 and not arid with P_th = 40.
#[test]
fn seventy_percent_in_winter_lowers_p_th() {
    assert_eq!(classify(&flat(20.0), &winter_share(0.699)), BSh);
    // The driest month is in summer, so the class is As.
    assert_eq!(classify(&flat(20.0), &winter_share(0.701)), As);
}

// At 20 °C, 600 mm is not arid with P_th = 54 and arid with P_th = 68.
#[test]
fn seventy_percent_in_summer_raises_p_th() {
    let summer_share = |s: f64| halves(600.0 * (1.0 - s) / 6.0, 600.0 * s / 6.0);
    assert_eq!(classify(&flat(20.0), &summer_share(0.699)), Aw);
    assert_eq!(classify(&flat(20.0), &summer_share(0.701)), BSh);
}

#[test]
fn mean_18_c_bounds_hot_and_cold_b() {
    assert_eq!(classify(&flat(18.0), &flat(1.0)), BWh);
    assert_eq!(classify(&flat(17.9), &flat(1.0)), BWk);
}

#[test]
fn driest_month_60_mm_bounds_af() {
    assert_eq!(classify(&flat(26.0), &one_dry(60.0, 3300.0)), Af);
    assert_eq!(classify(&flat(26.0), &one_dry(59.9, 3300.0)), Am);
}

// With a driest month of 50 mm, the line of Am is at 1250 mm a year.
#[test]
fn line_100_minus_map_over_25_bounds_am() {
    assert_eq!(classify(&flat(26.0), &one_dry(50.0, 1201.0)), Am);
    assert_eq!(classify(&flat(26.0), &one_dry(50.0, 1199.0)), Aw);
}

#[test]
fn driest_month_in_summer_makes_as() {
    let t = halves(25.0, 27.0);
    // January is in winter and April is in summer.
    let p = |january: f64, april: f64| {
        let mut p = flat(100.0);
        p[0] = january;
        p[3] = april;
        p
    };
    assert_eq!(classify(&t, &p(40.0, 39.9)), As);
    assert_eq!(classify(&t, &p(40.0, 40.0)), Aw);
    assert_eq!(classify(&t, &p(39.9, 40.0)), Aw);
}

#[test]
fn summer_40_mm_bounds_s() {
    let t = halves(5.0, 25.0);
    assert_eq!(classify(&t, &halves(200.0, 39.9)), Csa);
    assert_eq!(classify(&t, &halves(200.0, 40.0)), Cfa);
}

#[test]
fn a_third_of_the_wettest_winter_month_bounds_s() {
    let t = halves(5.0, 25.0);
    assert_eq!(classify(&t, &halves(90.3, 30.0)), Csa);
    assert_eq!(classify(&t, &halves(90.0, 30.0)), Cfa);
}

#[test]
fn a_tenth_of_the_wettest_summer_month_bounds_w() {
    let t = halves(5.0, 25.0);
    assert_eq!(classify(&t, &halves(19.9, 200.0)), Cwa);
    assert_eq!(classify(&t, &halves(20.0, 200.0)), Cfa);
}

#[test]
fn both_s_and_w_take_the_drier_half() {
    let t = halves(5.0, 25.0);
    // Summer 5 and 300 mm, winter 3 and 100 mm: both tests hold.
    let p = |summer_rest: f64, winter_rest: f64| {
        let mut p = halves(winter_rest, summer_rest);
        p[3] = 5.0;
        p[4] = 300.0;
        p[0] = 3.0;
        p[1] = 100.0;
        p
    };
    assert_eq!(classify(&t, &p(200.0, 50.0)), Cwa);
    assert_eq!(classify(&t, &p(20.0, 90.0)), Csa);
}

#[test]
fn warmest_month_22_c_bounds_a() {
    assert_eq!(classify(&halves(5.0, 22.0), &flat(80.0)), Cfa);
    assert_eq!(classify(&halves(5.0, 21.9), &flat(80.0)), Cfb);
}

#[test]
fn four_months_above_10_c_bound_b() {
    let p = flat(80.0);
    assert_eq!(
        classify(&with_summer(5.0, [15.0, 15.0, 15.0, 10.1, 8.0, 8.0]), &p),
        Cfb
    );
    assert_eq!(
        classify(&with_summer(5.0, [15.0, 15.0, 15.0, 10.0, 8.0, 8.0]), &p),
        Cfc
    );
}

#[test]
fn coldest_month_minus_38_c_bounds_d() {
    assert_eq!(classify(&short_summer(-38.0), &flat(80.0)), Dfc);
    assert_eq!(classify(&short_summer(-38.1), &flat(80.0)), Dfd);
}

#[test]
fn summer_is_the_warmer_half() {
    // Rain from April to September, dry October to March.
    let p = halves(9.0, 100.0);
    assert_eq!(classify(&halves(5.0, 25.0), &p), Cwa);
    // In the south, October to March is summer, so the same rain gives a dry summer.
    assert_eq!(classify(&halves(25.0, 5.0), &p), Csa);
}

#[test]
fn daily_precipitation_uses_the_month_lengths() {
    let days = [
        31.0, 28.0, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0,
    ];
    let t = [
        5.0f32, 5.0, 5.0, 25.0, 25.0, 25.0, 25.0, 25.0, 25.0, 5.0, 5.0, 5.0,
    ];
    // 39.9 mm in each summer month gives Csa, and 40 mm gives Cfa.
    for (mm, class) in [(39.9, Csa), (40.1, Cfa)] {
        let p_month = halves(200.0, mm);
        let p_day: [f32; 12] = std::array::from_fn(|m| (p_month[m] / days[m]) as f32);
        assert_eq!(classify_daily(&t, &p_day), class);
    }
}

#[test]
fn class_table_is_consistent() {
    for (i, c) in Class::BECK.into_iter().enumerate() {
        assert_eq!(c.beck_index() as usize, i + 1);
        assert_eq!(Class::from_beck_index(i as u8 + 1), Some(c));
        assert_eq!(c.scored(), c);
        assert_eq!(Class::ALL[i], c);
    }
    assert_eq!(Class::ALL[30], As);
    assert_eq!(As.scored(), Aw);
    assert_eq!(As.beck_index(), 3);
    assert_eq!(Class::from_beck_index(0), None);
    assert_eq!(Class::from_beck_index(31), None);
    assert_eq!(Cfb.code(), "Cfb");
    assert_eq!(Cfb.name(), "Temperate oceanic");
    assert_eq!(BWh.main(), MainClass::B);
    assert_eq!(ET.main(), MainClass::E);
    assert_ne!(As.color(), Aw.color());
    let mut colors: Vec<_> = Class::ALL.iter().map(|c| c.color()).collect();
    colors.sort();
    colors.dedup();
    assert_eq!(colors.len(), 31);
}

#[test]
fn agreement_weights_cells_and_counts_as_as_aw() {
    let model = [Some(As), Some(Aw), Some(BSh), Some(Cfb), None, Some(Af)];
    let reference = [Some(Aw), Some(Aw), Some(BWh), Some(Cfb), Some(Cfb), None];
    let weights = [1.0, 1.0, 2.0, 4.0, 5.0, 6.0];
    let a = agreement(&model, &reference, &weights);
    assert_eq!(a.weight, 8.0);
    assert!((a.full - 6.0 / 8.0).abs() < 1e-12);
    assert!((a.main - 1.0).abs() < 1e-12);
    assert_eq!(
        a.confusion,
        vec![(Cfb, Cfb, 1.0), (Aw, Aw, 1.0), (BWh, BSh, 1.0)]
    );
    assert_eq!(confusion_lines(&a, 0.1), vec!["100 % of BWh cells are BSh"]);
}

#[test]
fn confusion_lines_skip_small_shares() {
    let model = [
        Some(Aw),
        Some(BWh),
        Some(BWh),
        Some(BWh),
        Some(BSh),
        Some(Cfa),
    ];
    let reference = [Some(BWh); 6];
    let weights = [0.18, 0.5, 0.2, 0.07, 0.04, 0.01];
    let a = agreement(&model, &reference, &weights);
    assert!((a.full - 0.77).abs() < 1e-12);
    assert!((a.main - 0.81).abs() < 1e-12);
    assert_eq!(
        confusion_lines(&a, 0.03),
        vec!["18 % of BWh cells are Aw", "4 % of BWh cells are BSh"]
    );
}
