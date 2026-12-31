//! Work on all threads. The results do not depend on the number of threads.

use std::cell::Cell;
use std::sync::{Mutex, PoisonError};

/// The least number of cells for one thread. The start of a thread takes
/// longer than the work on fewer cells.
const LEAST: usize = 4096;

thread_local! {
    /// The number of threads for the work that this thread starts, or 0 for
    /// all threads of the machine.
    static SHARE: Cell<usize> = const { Cell::new(0) };
}

/// The number of threads for the work of the calling thread: all threads of
/// the machine, or in a task of `tasks`, the share of that task.
pub(crate) fn threads() -> usize {
    match SHARE.get() {
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
        share => share,
    }
}

/// The number of cells of one thread for work on `count` cells.
fn part(count: usize, least: usize) -> usize {
    count.div_ceil(threads()).max(least).max(1)
}

/// The values of `f` for the numbers from 0 to `count`, in order. Each
/// value is a large piece of work, so each thread takes one value at a time,
/// and the values share the threads.
pub(crate) fn tasks<T: Send>(count: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = threads().min(count);
    let share = (threads() / workers.max(1)).max(1);
    let work = || {
        let before = SHARE.replace(share);
        let mut done = Vec::new();
        loop {
            let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if k >= count {
                SHARE.set(before);
                return done;
            }
            done.push((k, f(k)));
        }
    };
    let mut done = if workers < 2 {
        work()
    } else {
        std::thread::scope(|scope| {
            let handles: Vec<_> = (1..workers).map(|_| scope.spawn(work)).collect();
            let mut done = work();
            for h in handles {
                done.extend(h.join().expect("a worker thread panicked"));
            }
            done
        })
    };
    done.sort_unstable_by_key(|(k, _)| *k);
    done.into_iter().map(|(_, value)| value).collect()
}

/// The values of `f` for the numbers from 0 to `count`, in order, as `tasks`
/// gives them. The work inside a value runs on one thread.
pub(crate) fn alone<T: Send>(count: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    tasks(count, |k| {
        let before = SHARE.replace(1);
        let value = f(k);
        SHARE.set(before);
        value
    })
}

/// The values of `a` and `b`, which run at the same time.
pub(crate) fn both<A: Send, B>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B) -> (A, B) {
    std::thread::scope(|scope| {
        let a = scope.spawn(a);
        let b = b();
        (a.join().expect("a worker thread panicked"), b)
    })
}

/// The values of `f` for the cells from 0 to `count`, in order.
pub(crate) fn cells<T: Send + Copy + Default>(
    count: usize,
    f: impl Fn(usize) -> T + Sync,
) -> Vec<T> {
    let mut out = vec![T::default(); count];
    fill(&mut out, f);
    out
}

/// Sets each cell of `out` to the value of `f`.
pub(crate) fn fill<T: Send>(out: &mut [T], f: impl Fn(usize) -> T + Sync) {
    chunks(out, 1, LEAST, |from, chunk| {
        for (k, value) in chunk.iter_mut().enumerate() {
            *value = f(from + k);
        }
    });
}

/// Calls `f` with the number and the cells of each row of `width` cells.
pub(crate) fn rows<T: Send>(data: &mut [T], width: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let width = width.max(1);
    chunks(data, width, LEAST, |from, chunk| {
        for (k, row) in chunk.chunks_mut(width).enumerate() {
            f(from / width + k, row);
        }
    });
}

/// The parts of `chunks` for each thread. Some parts take longer than
/// others, so a thread takes the next part when it is done with one.
const PARTS: usize = 4;

/// Splits `data` into parts of whole groups of `group` cells and at least
/// `least` cells. Calls `f` with the first cell and the cells of each part.
pub(crate) fn chunks<T: Send>(
    data: &mut [T],
    group: usize,
    least: usize,
    f: impl Fn(usize, &mut [T]) + Sync,
) {
    let size = (data.len().div_ceil(PARTS * threads())).max(least).max(1);
    let size = size.div_ceil(group) * group;
    if data.len() <= size {
        if !data.is_empty() {
            f(0, data);
        }
        return;
    }
    let workers = threads().min(data.len().div_ceil(size));
    let parts = Mutex::new(data.chunks_mut(size).enumerate());
    let work = || {
        loop {
            let part = parts.lock().unwrap_or_else(PoisonError::into_inner).next();
            let Some((k, chunk)) = part else {
                return;
            };
            f(k * size, chunk);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..workers {
            scope.spawn(work);
        }
        work();
    });
}

/// The ranges of the numbers below `count`, one for each thread.
pub(crate) fn ranges(count: usize) -> Vec<std::ops::Range<usize>> {
    let size = part(count, LEAST);
    (0..count)
        .step_by(size)
        .map(|from| from..(from + size).min(count))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_values_are_in_order() {
        for count in [0, 1, LEAST, 100_003] {
            let want: Vec<usize> = (0..count).map(|k| 3 * k).collect();
            assert!(cells(count, |k| 3 * k) == want);
            assert!(ranges(count).into_iter().flatten().eq(0..count));
        }
        assert_eq!(
            tasks(40, |k| k * k),
            (0..40).map(|k| k * k).collect::<Vec<_>>()
        );
        let mut data = vec![0; 7 * 5001];
        rows(&mut data, 7, |y, row| {
            row.iter_mut().enumerate().for_each(|(x, v)| *v = 7 * y + x);
        });
        assert!(data.into_iter().eq(0..7 * 5001));
    }
}
