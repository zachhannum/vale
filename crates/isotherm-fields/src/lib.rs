//! The result grids of the climate model, on the cube map of the world.

use std::collections::VecDeque;
use std::sync::Arc;

pub use isotherm_world::World;

/// The number of finished years that [`Means`] keeps.
pub const KEEP_YEARS: usize = 3;

/// The number of texels of the six faces of a cube map.
pub fn cells(face_size: usize) -> usize {
    6 * face_size * face_size
}

/// An output of the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Output {
    /// The surface air temperature at the height of the cell, in °C.
    Temperature,
    /// The fraction of the cell under ice, from 0 to 1.
    IceCover,
    /// The sea-level pressure, in hPa.
    Pressure,
    /// The eastward part of the surface wind, in m/s.
    WindEast,
    /// The northward part of the surface wind, in m/s.
    WindNorth,
    /// The eastward part of the surface current, in m/s. 0 on land.
    CurrentEast,
    /// The northward part of the surface current, in m/s. 0 on land.
    CurrentNorth,
    /// The temperature of the mixed layer of the sea, in °C. 0 on land.
    SeaSurfaceTemperature,
    /// The specific humidity of the air near the ground, in g/kg.
    Humidity,
    /// The fraction of the sky under cloud, from 0 to 1.
    CloudCover,
    /// The rain and the snow that fall, as water, in mm/day.
    Precipitation,
    /// The snow that falls, as water, in mm/day.
    Snowfall,
    /// The water in the soil, in mm. 0 on the sea.
    SoilWater,
    /// The fraction of the ground under plants, from 0 to 1. 0 on the sea.
    Vegetation,
    /// The water that flows out of the soil, in mm/day.
    Runoff,
}

impl Output {
    pub const ALL: [Output; 15] = [
        Output::Temperature,
        Output::IceCover,
        Output::Pressure,
        Output::WindEast,
        Output::WindNorth,
        Output::CurrentEast,
        Output::CurrentNorth,
        Output::SeaSurfaceTemperature,
        Output::Humidity,
        Output::CloudCover,
        Output::Precipitation,
        Output::Snowfall,
        Output::SoilWater,
        Output::Vegetation,
        Output::Runoff,
    ];

    /// The name of the output in the world file.
    pub fn key(self) -> &'static str {
        match self {
            Output::Temperature => "temperature",
            Output::IceCover => "ice_cover",
            Output::Pressure => "pressure",
            Output::WindEast => "wind_east",
            Output::WindNorth => "wind_north",
            Output::CurrentEast => "current_east",
            Output::CurrentNorth => "current_north",
            Output::SeaSurfaceTemperature => "sea_surface_temperature",
            Output::Humidity => "humidity",
            Output::CloudCover => "cloud_cover",
            Output::Precipitation => "precipitation",
            Output::Snowfall => "snowfall",
            Output::SoilWater => "soil_water",
            Output::Vegetation => "vegetation",
            Output::Runoff => "runoff",
        }
    }

    pub fn from_key(key: &str) -> Option<Output> {
        Output::ALL.into_iter().find(|o| o.key() == key)
    }
}

/// A month from 0 to 11, or the year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Month(usize),
    Year,
}

/// One output of the model: a grid for each month and the yearly mean.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub face_size: usize,
    pub months: [Vec<f32>; 12],
    pub year: Vec<f32>,
    /// The months that hold a mean.
    pub filled: [bool; 12],
}

impl Field {
    /// A field with all values at zero and no month filled.
    pub fn new(face_size: usize) -> Field {
        let n = cells(face_size);
        Field {
            face_size,
            months: std::array::from_fn(|_| vec![0.0; n]),
            year: vec![0.0; n],
            filled: [false; 12],
        }
    }

    /// Sets the yearly mean of each cell to the mean of the twelve months.
    pub fn update_year(&mut self) {
        for (i, year) in self.year.iter_mut().enumerate() {
            let sum: f32 = self.months.iter().map(|month| month[i]).sum();
            *year = sum / 12.0;
        }
    }

    /// The grid of a period, or `None` before the model fills it. The year
    /// is filled when all twelve months are.
    pub fn get(&self, period: Period) -> Option<&[f32]> {
        match period {
            Period::Month(m) => self.filled[m].then_some(&self.months[m][..]),
            Period::Year => self.filled.iter().all(|&f| f).then_some(&self.year[..]),
        }
    }
}

/// The sums of the month that the model is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Partial {
    pub month: usize,
    /// The number of steps in the sums.
    pub count: u32,
    /// One sum for each output, in the order of the outputs of [`Means`].
    pub sums: Vec<Vec<f64>>,
}

/// The monthly and yearly means of the outputs of a run. A month that ends
/// replaces the mean of the same month of the year before. The means also
/// keep the fields of the last [`KEEP_YEARS`] finished years. A finished
/// year does not change, so a copy of the means shares it.
#[derive(Clone, Debug, PartialEq)]
pub struct Means {
    outputs: Vec<Output>,
    fields: Vec<Field>,
    /// The fields of the finished years, the newest last.
    done: VecDeque<Arc<Vec<Field>>>,
    partial: Partial,
}

impl Means {
    pub fn new(face_size: usize, outputs: &[Output]) -> Means {
        let n = cells(face_size);
        Means {
            outputs: outputs.to_vec(),
            fields: outputs.iter().map(|_| Field::new(face_size)).collect(),
            done: VecDeque::with_capacity(KEEP_YEARS),
            partial: Partial {
                month: 0,
                count: 0,
                sums: outputs.iter().map(|_| vec![0.0; n]).collect(),
            },
        }
    }

    /// Joins saved fields, finished years with the newest last, and sums.
    /// `None` if the parts do not match.
    pub fn from_parts(
        outputs: &[Output],
        fields: Vec<Field>,
        done: Vec<Vec<Field>>,
        partial: Partial,
    ) -> Option<Means> {
        let n = fields.first().map(|f| cells(f.face_size))?;
        let fits_grid = |fields: &[Field]| {
            fields.len() == outputs.len() && fields.iter().all(|f| cells(f.face_size) == n)
        };
        let fits = fits_grid(&fields)
            && done.len() <= KEEP_YEARS
            && done.iter().all(|year| fits_grid(year))
            && partial.sums.len() == outputs.len()
            && partial.month < 12
            && partial.sums.iter().all(|s| s.len() == n);
        let mut kept = VecDeque::with_capacity(KEEP_YEARS);
        kept.extend(done.into_iter().map(Arc::new));
        fits.then(|| Means {
            outputs: outputs.to_vec(),
            fields,
            done: kept,
            partial,
        })
    }

    pub fn outputs(&self) -> &[Output] {
        &self.outputs
    }

    /// Adds the values of one step in `month`, one slice for each output.
    /// A step in another month first closes the month of the sums.
    pub fn add(&mut self, month: usize, values: &[&[f64]]) {
        assert_eq!(values.len(), self.outputs.len());
        if month != self.partial.month {
            self.close();
            self.partial.month = month;
        }
        for (sum, v) in self.partial.sums.iter_mut().zip(values) {
            for (s, x) in sum.iter_mut().zip(v.iter()) {
                *s += x;
            }
        }
        self.partial.count += 1;
    }

    /// Adds the sums of `count` steps in `month`, one slice for each output.
    /// A step in another month first closes the month of the sums.
    pub fn add_sums(&mut self, month: usize, sums: &[&[f32]], count: u32) {
        assert_eq!(sums.len(), self.outputs.len());
        if month != self.partial.month {
            self.close();
            self.partial.month = month;
        }
        for (sum, v) in self.partial.sums.iter_mut().zip(sums) {
            for (s, x) in sum.iter_mut().zip(v.iter()) {
                *s += f64::from(*x);
            }
        }
        self.partial.count += count;
    }

    /// Writes the mean of the sums to their month and clears the sums.
    pub fn close(&mut self) {
        let p = &mut self.partial;
        if p.count == 0 {
            return;
        }
        let k = f64::from(p.count);
        for (field, sum) in self.fields.iter_mut().zip(&mut p.sums) {
            for (out, s) in field.months[p.month].iter_mut().zip(sum.iter_mut()) {
                *out = (*s / k) as f32;
                *s = 0.0;
            }
            field.filled[p.month] = true;
            if field.filled.iter().all(|&f| f) {
                field.update_year();
            }
        }
        p.count = 0;
        if p.month == 11 && self.fields.iter().all(|f| f.filled.iter().all(|&f| f)) {
            self.finish_year();
        }
    }

    /// Keeps a copy of the fields as a finished year, and reuses the
    /// grids of the oldest year when the history is full and no copy of
    /// the means shares them.
    fn finish_year(&mut self) {
        if self.done.len() == KEEP_YEARS {
            let mut oldest = self.done.pop_front().unwrap();
            match Arc::get_mut(&mut oldest) {
                Some(grids) => grids.clone_from(&self.fields),
                None => oldest = Arc::new(self.fields.clone()),
            }
            self.done.push_back(oldest);
        } else {
            self.done.push_back(Arc::new(self.fields.clone()));
        }
    }

    /// The fields of the last finished year, one for each output.
    pub fn last_year(&self) -> Option<&[Field]> {
        self.done.back().map(|year| year.as_slice())
    }

    /// The number of finished years that the means keep, at most
    /// [`KEEP_YEARS`].
    pub fn finished_years(&self) -> usize {
        self.done.len()
    }

    /// The kept finished years, the newest last.
    pub fn done(&self) -> impl DoubleEndedIterator<Item = &[Field]> + ExactSizeIterator {
        self.done.iter().map(|year| year.as_slice())
    }

    /// The mean of each month and of the year over the last `k` finished
    /// years, one field for each output. `None` with fewer than `k` years.
    pub fn mean_of_years(&self, k: usize) -> Option<Vec<Field>> {
        if k == 0 || self.done.len() < k {
            return None;
        }
        let years: Vec<&Vec<Field>> = self.done.iter().rev().take(k).map(|y| &**y).collect();
        let scale = 1.0 / k as f32;
        let mean = (0..self.outputs.len())
            .map(|o| {
                let mut field = Field::new(years[0][o].face_size);
                field.filled = [true; 12];
                for year in &years {
                    for (out, month) in field.months.iter_mut().zip(&year[o].months) {
                        for (x, v) in out.iter_mut().zip(month) {
                            *x += v * scale;
                        }
                    }
                }
                field.update_year();
                field
            })
            .collect();
        Some(mean)
    }

    /// The field of an output. Panics if the run does not keep it.
    pub fn field(&self, output: Output) -> &Field {
        let i = self.outputs.iter().position(|&o| o == output).unwrap();
        &self.fields[i]
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    pub fn partial(&self) -> &Partial {
        &self.partial
    }

    /// The bytes that the grids allocate on the heap.
    pub fn heap_bytes(&self) -> u64 {
        let grids = |fields: &Vec<Field>| -> usize {
            let f32s: usize = fields
                .iter()
                .map(|f| f.year.capacity() + f.months.iter().map(Vec::capacity).sum::<usize>())
                .sum();
            f32s * 4 + fields.capacity() * size_of::<Field>()
        };
        let f64s: usize = self.partial.sums.iter().map(Vec::capacity).sum();
        let done = self.done.capacity() * size_of::<Arc<Vec<Field>>>();
        let vecs = self.partial.sums.capacity() * size_of::<Vec<f64>>()
            + self.outputs.capacity() * size_of::<Output>();
        (grids(&self.fields) + done + f64s * 8 + vecs) as u64 + self.shared_bytes()
    }

    /// The bytes of the finished years, which a copy of the means shares.
    pub fn shared_bytes(&self) -> u64 {
        let year = |fields: &Arc<Vec<Field>>| -> usize {
            let f32s: usize = fields
                .iter()
                .map(|f| f.year.capacity() + f.months.iter().map(Vec::capacity).sum::<usize>())
                .sum();
            // The counts of the shared pointer and the list of the fields.
            f32s * 4 + fields.capacity() * size_of::<Field>() + 16 + size_of::<Vec<Field>>()
        };
        self.done.iter().map(year).sum::<usize>() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sums_of_steps_give_the_same_mean_as_the_steps() {
        let mut steps = Means::new(2, &[Output::Temperature]);
        let mut sums = Means::new(2, &[Output::Temperature]);
        let n = cells(2);
        let mut total = vec![0.0f32; n];
        for k in 0..30 {
            let v: Vec<f64> = (0..n).map(|i| (i + k) as f64 * 0.5).collect();
            steps.add(0, &[&v]);
            for (t, x) in total.iter_mut().zip(&v) {
                *t += *x as f32;
            }
        }
        sums.add_sums(0, &[&total[..]], 30);
        steps.close();
        sums.close();
        assert_eq!(
            steps.field(Output::Temperature),
            sums.field(Output::Temperature)
        );
    }

    #[test]
    fn year_is_the_mean_of_the_months() {
        let mut field = Field::new(2);
        assert_eq!(field.year.len(), 24);
        for (m, month) in field.months.iter_mut().enumerate() {
            month[5] = m as f32;
        }
        field.update_year();
        assert_eq!(field.year[5], 5.5);
        assert_eq!(field.year[0], 0.0);
    }

    #[test]
    fn a_month_holds_the_mean_of_its_steps_when_the_next_month_starts() {
        let mut means = Means::new(1, &[Output::Temperature]);
        means.add(0, &[&[1.0; 6]]);
        means.add(0, &[&[3.0; 6]]);
        let field = means.field(Output::Temperature);
        assert_eq!(field.get(Period::Month(0)), None);
        means.add(1, &[&[10.0; 6]]);
        let field = means.field(Output::Temperature);
        assert_eq!(field.get(Period::Month(0)), Some(&[2.0; 6][..]));
        assert_eq!(field.get(Period::Month(1)), None);
        assert_eq!(means.partial().count, 1);
    }

    #[test]
    fn the_year_fills_with_the_last_month() {
        let mut means = Means::new(1, &[Output::Temperature, Output::IceCover]);
        for m in 0..12 {
            means.add(m, &[&[m as f64; 6], &[0.5; 6]]);
        }
        assert_eq!(means.field(Output::Temperature).get(Period::Year), None);
        means.close();
        let year = means.field(Output::Temperature).get(Period::Year).unwrap();
        assert_eq!(year[0], 5.5);
        assert_eq!(
            means.field(Output::IceCover).get(Period::Year).unwrap()[3],
            0.5
        );
    }

    #[test]
    fn a_new_year_replaces_the_month() {
        let mut means = Means::new(1, &[Output::Temperature]);
        means.add(0, &[&[1.0; 6]]);
        means.add(1, &[&[1.0; 6]]);
        means.add(0, &[&[7.0; 6]]);
        means.close();
        let field = means.field(Output::Temperature);
        assert_eq!(field.get(Period::Month(0)).unwrap()[0], 7.0);
    }

    #[test]
    fn saved_parts_restore_a_partial_month() {
        let mut means = Means::new(1, &[Output::Temperature]);
        means.add(0, &[&[2.0; 6]]);
        means.add(1, &[&[4.0; 6]]);
        let restored = Means::from_parts(
            means.outputs(),
            means.fields().to_vec(),
            Vec::new(),
            means.partial().clone(),
        )
        .unwrap();
        assert_eq!(restored, means);
        let bad = Partial {
            month: 0,
            count: 0,
            sums: vec![vec![0.0; 5]],
        };
        let fields = means.fields().to_vec();
        assert!(Means::from_parts(means.outputs(), fields, Vec::new(), bad).is_none());
    }

    /// Runs whole years in which each value of month `m` of year `y` is
    /// `100 y + m`, from year `first`.
    fn run_years(means: &mut Means, first: usize, years: usize) {
        for y in first..first + years {
            for m in 0..12 {
                means.add(m, &[&[(100 * y + m) as f64; 6]]);
            }
        }
    }

    #[test]
    fn a_finished_year_is_kept_when_its_last_month_closes() {
        let mut means = Means::new(1, &[Output::Temperature]);
        run_years(&mut means, 0, 1);
        assert_eq!(means.finished_years(), 0);
        assert!(means.last_year().is_none());
        means.add(0, &[&[0.0; 6]]);
        assert_eq!(means.finished_years(), 1);
        let year = &means.last_year().unwrap()[0];
        assert_eq!(year.get(Period::Month(11)).unwrap()[0], 11.0);
        assert_eq!(year.get(Period::Year).unwrap()[0], 5.5);
    }

    #[test]
    fn the_history_keeps_the_last_three_years() {
        let mut means = Means::new(1, &[Output::Temperature]);
        run_years(&mut means, 0, 5);
        means.close();
        assert_eq!(means.finished_years(), KEEP_YEARS);
        let firsts: Vec<f32> = means.done().map(|y| y[0].months[0][0]).collect();
        assert_eq!(firsts, [200.0, 300.0, 400.0]);
        assert_eq!(means.last_year().unwrap()[0].months[3][0], 403.0);
    }

    #[test]
    fn the_mean_of_years_averages_each_month() {
        let mut means = Means::new(1, &[Output::Temperature]);
        run_years(&mut means, 0, 4);
        means.close();
        assert!(means.mean_of_years(4).is_none());
        let mean = means.mean_of_years(3).unwrap();
        assert_eq!(mean[0].get(Period::Month(2)).unwrap()[0], 202.0);
        assert_eq!(mean[0].get(Period::Year).unwrap()[0], 205.5);
        let last = means.mean_of_years(1).unwrap();
        assert_eq!(last[0].months[2][0], 302.0);
    }

    #[test]
    fn saved_parts_restore_the_finished_years() {
        let mut means = Means::new(1, &[Output::Temperature]);
        run_years(&mut means, 0, 2);
        means.add(0, &[&[1.0; 6]]);
        let done: Vec<Vec<Field>> = means.done().map(<[Field]>::to_vec).collect();
        let restored = Means::from_parts(
            means.outputs(),
            means.fields().to_vec(),
            done.clone(),
            means.partial().clone(),
        )
        .unwrap();
        assert_eq!(restored, means);
        let too_many = vec![done[0].clone(); KEEP_YEARS + 1];
        let (fields, partial) = (means.fields().to_vec(), means.partial().clone());
        assert!(Means::from_parts(means.outputs(), fields, too_many, partial).is_none());
    }

    #[test]
    fn heap_bytes_count_the_finished_years() {
        let mut means = Means::new(2, &[Output::Temperature]);
        let empty = means.heap_bytes();
        for y in 0..5 {
            for m in 0..12 {
                means.add(m, &[&[(y + m) as f64; 24]]);
            }
        }
        means.close();
        let year = 24 * 13 * 4 + size_of::<Field>() + 16 + size_of::<Vec<Field>>();
        assert_eq!(means.heap_bytes(), empty + (KEEP_YEARS * year) as u64);
        assert_eq!(means.shared_bytes(), (KEEP_YEARS * year) as u64);
    }

    #[test]
    fn a_copy_shares_the_finished_years_and_the_original_goes_on() {
        let mut means = Means::new(1, &[Output::Temperature]);
        run_years(&mut means, 0, 3);
        means.close();
        let copy = means.clone();
        run_years(&mut means, 3, 2);
        means.close();
        let firsts: Vec<f32> = copy.done().map(|y| y[0].months[0][0]).collect();
        assert_eq!(firsts, [0.0, 100.0, 200.0]);
        let firsts: Vec<f32> = means.done().map(|y| y[0].months[0][0]).collect();
        assert_eq!(firsts, [200.0, 300.0, 400.0]);
    }

    #[test]
    fn heap_bytes_count_the_grids() {
        let means = Means::new(2, &[Output::Temperature, Output::IceCover]);
        let grids = 2 * 24 * (13 * 4 + 8);
        let bytes = means.heap_bytes() as usize;
        assert!(bytes >= grids && bytes < grids + 1024, "{bytes}");
    }

    #[test]
    fn output_keys_round_trip() {
        for o in Output::ALL {
            assert_eq!(Output::from_key(o.key()), Some(o));
        }
    }

    #[test]
    fn the_water_outputs_have_their_keys() {
        let keys: Vec<&str> = Output::ALL[8..].iter().map(|o| o.key()).collect();
        assert_eq!(
            keys,
            [
                "humidity",
                "cloud_cover",
                "precipitation",
                "snowfall",
                "soil_water",
                "vegetation",
                "runoff"
            ]
        );
    }
}
