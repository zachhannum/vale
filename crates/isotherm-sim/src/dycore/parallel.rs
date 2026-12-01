//! Loops over the levels or the cells of the core on `std::thread::scope`.
//! An item always has the same work, so the result does not depend on the
//! number of threads.

/// Runs `f` on contiguous chunks of `items`, one chunk for each thread.
fn run<T: Send, F: Fn(&mut [T]) + Sync>(threads: usize, items: &mut [T], f: F) {
    if threads <= 1 || items.len() <= 1 {
        f(items);
        return;
    }
    let per = items.len().div_ceil(threads);
    let f = &f;
    std::thread::scope(|s| {
        for chunk in items.chunks_mut(per) {
            s.spawn(move || f(chunk));
        }
    });
}

/// Calls `f(k, &mut extra[k], outs)` for each item `k`, where `outs` holds
/// the slice of item `k` of each array. An array `(a, stride)` is cut into
/// slices of `stride` values.
pub fn for_each<const K: usize, W: Send, F>(
    threads: usize,
    extra: &mut [W],
    outs: [(&mut [f64], usize); K],
    f: F,
) where
    F: Fn(usize, &mut W, [&mut [f64]; K]) + Sync,
{
    let mut iters = outs.map(|(a, s)| a.chunks_mut(s));
    let mut items: Vec<(usize, &mut W, [&mut [f64]; K])> = extra
        .iter_mut()
        .enumerate()
        .map(|(k, w)| {
            (
                k,
                w,
                std::array::from_fn(|j| iters[j].next().expect("an array is too short")),
            )
        })
        .collect();
    run(threads, &mut items, |chunk| {
        for (k, w, o) in chunk.iter_mut() {
            let o = std::array::from_fn(|j| std::mem::take(&mut o[j]));
            f(*k, w, o);
        }
    });
}

/// The same for items that have no work buffer.
pub fn for_levels<const K: usize, F>(
    threads: usize,
    count: usize,
    outs: [(&mut [f64], usize); K],
    f: F,
) where
    F: Fn(usize, [&mut [f64]; K]) + Sync,
{
    let mut none = vec![(); count];
    for_each(threads, &mut none, outs, |k, _, o| f(k, o));
}

/// Cuts the `cells` of each level of the arrays into chunks, one for each
/// thread, and calls `f(first, slices)` for each chunk. `slices[j][k]` is
/// the part of level `k` of array `j`. An array is `(values, levels)`.
pub fn for_chunks<const K: usize, F>(
    threads: usize,
    cells: usize,
    outs: [(&mut [f64], usize); K],
    f: F,
) where
    F: Fn(usize, &mut [Vec<&mut [f64]>; K]) + Sync,
{
    let per = cells.div_ceil(threads.max(1));
    let count = cells.div_ceil(per);
    let mut items: Vec<(usize, [Vec<&mut [f64]>; K])> = (0..count)
        .map(|t| (t * per, std::array::from_fn(|_| Vec::new())))
        .collect();
    for (j, (array, levels)) in outs.into_iter().enumerate() {
        assert_eq!(array.len(), levels * cells);
        for level in array.chunks_mut(cells) {
            for (t, part) in level.chunks_mut(per).enumerate() {
                items[t].1[j].push(part);
            }
        }
    }
    if count <= 1 {
        for (first, slices) in items.iter_mut() {
            f(*first, slices);
        }
        return;
    }
    let f = &f;
    std::thread::scope(|s| {
        for (first, slices) in items.iter_mut() {
            s.spawn(move || f(*first, slices));
        }
    });
}
