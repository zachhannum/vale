//! A sparse LU factorization without pivoting, for a matrix whose pattern is
//! symmetric, with a nested-dissection ordering.
//!
//! The ordering splits the unknowns at the median of the coordinate with the
//! largest spread, and puts the unknowns of one half that touch the other
//! half last (George 1973). The factorization is the up-looking method of
//! Davis (2006, chapter 4) for Cholesky, applied to the rows of `L` and the
//! columns of `U` at once. Without pivoting, `L` and `Uᵀ` have the pattern of
//! the Cholesky factor of the matrix. The method is stable for a matrix that
//! is diagonally dominant by rows or by columns (Golub and Van Loan 2013,
//! section 3.4.3).

const NONE: u32 = u32::MAX;
/// The largest block that the ordering does not split.
const LEAF: usize = 32;
/// The most entries of a row that the ordering places in its blocks.
const DENSE: usize = 16;

/// The factors `L U = P A Pᵀ`: `L` with a unit diagonal by columns, `U` by
/// rows without its diagonal, and the diagonal of `U`.
pub struct SparseLu {
    /// The position of each unknown in the order of the factors.
    position: Vec<u32>,
    ptr: Vec<usize>,
    /// The rows of each column of `L`, which are the columns of each row of
    /// `U`.
    index: Vec<u32>,
    lower: Vec<f64>,
    upper: Vec<f64>,
    diag: Vec<f64>,
}

impl SparseLu {
    /// Factors the matrix with the rows `rows`, each a list of its columns
    /// and values. Duplicate entries of a row sum. The pattern must be
    /// symmetric. `points` places each unknown for the ordering. Returns
    /// `None` if a pivot is 0 or not finite, or if the factors and the
    /// buffers of the factorization would take more than `max_bytes`.
    pub fn new(
        mut rows: Vec<Vec<(u32, f64)>>,
        points: Vec<[f64; 3]>,
        max_bytes: u64,
    ) -> Option<SparseLu> {
        let n = rows.len();
        let order = dissection_order(&rows, &points);
        drop(points);
        let mut position = vec![0u32; n];
        for (new, &old) in order.iter().enumerate() {
            position[old as usize] = new as u32;
        }
        // The permuted matrix by rows, sorted and without duplicates. Each
        // row of `rows` goes as soon as it is copied.
        let entries: usize = rows.iter().map(Vec::len).sum();
        let mut row_ptr = Vec::with_capacity(n + 1);
        row_ptr.push(0u32);
        let mut row_col = Vec::with_capacity(entries);
        let mut row_val = Vec::with_capacity(entries);
        let mut list: Vec<(u32, f64)> = Vec::new();
        for &old in &order {
            let row = std::mem::take(&mut rows[old as usize]);
            list.clear();
            list.extend(row.iter().map(|&(c, v)| (position[c as usize], v)));
            drop(row);
            list.sort_by_key(|&(c, _)| c);
            list.dedup_by(|b, a| {
                let same = a.0 == b.0;
                if same {
                    a.1 += b.1;
                }
                same
            });
            for &(c, v) in &list {
                row_col.push(c);
                row_val.push(v);
            }
            row_ptr.push(row_col.len() as u32);
        }
        drop((rows, order, list));
        // The same matrix by columns, each column in the order of its rows.
        let mut col_ptr = vec![0u32; n + 1];
        for &c in &row_col {
            col_ptr[c as usize + 1] += 1;
        }
        for j in 0..n {
            col_ptr[j + 1] += col_ptr[j];
        }
        let mut col_row = vec![0u32; row_col.len()];
        let mut col_val = vec![0.0; row_col.len()];
        let mut next: Vec<u32> = col_ptr[..n].to_vec();
        for r in 0..n {
            for p in row_ptr[r] as usize..row_ptr[r + 1] as usize {
                let q = &mut next[row_col[p] as usize];
                col_row[*q as usize] = r as u32;
                col_val[*q as usize] = row_val[p];
                *q += 1;
            }
        }
        drop(next);
        let col = |k: usize| &col_row[col_ptr[k] as usize..col_ptr[k + 1] as usize];
        let parent = etree(n, col);
        // The count of each column of L.
        let mut count = vec![0usize; n];
        let mut mark = vec![NONE; n];
        let mut stack = vec![0u32; n];
        for k in 0..n {
            let top = ereach(col(k), k, &parent, &mut mark, &mut stack);
            for &j in &stack[top..] {
                count[j as usize] += 1;
            }
        }
        let mut ptr = vec![0usize; n + 1];
        for j in 0..n {
            ptr[j + 1] = ptr[j] + count[j];
        }
        let total = ptr[n];
        // The buffers that live with the factors: the matrix by rows and by
        // columns, the elimination tree, the marks, the stack, the next free
        // place of each column of L, and the scattered row and column.
        let matrix = (row_ptr.capacity() + col_ptr.capacity()) * 4
            + row_col.capacity() * 4
            + row_val.capacity() * 8
            + col_row.capacity() * 4
            + col_val.capacity() * 8;
        let buffers = matrix + n * (4 + 4 + 4 + 8 + 8 + 8);
        if Self::bytes(n, total) + buffers as u64 > max_bytes {
            return None;
        }
        // The next free place of each column of L.
        let mut fill = count;
        fill.copy_from_slice(&ptr[..n]);
        let mut index = vec![0u32; total];
        let mut lower = vec![0.0; total];
        let mut upper = vec![0.0; total];
        let mut diag = vec![0.0; n];
        // The column `k` of U above the diagonal, and the row `k` of L left
        // of it, scattered.
        let mut x = vec![0.0; n];
        let mut y = vec![0.0; n];
        mark.fill(NONE);
        for k in 0..n {
            let top = ereach(col(k), k, &parent, &mut mark, &mut stack);
            let mut d = 0.0;
            for p in col_ptr[k] as usize..col_ptr[k + 1] as usize {
                let i = col_row[p] as usize;
                if i <= k {
                    x[i] = col_val[p];
                }
            }
            for p in row_ptr[k] as usize..row_ptr[k + 1] as usize {
                let j = row_col[p] as usize;
                if j < k {
                    y[j] = row_val[p];
                }
            }
            d += x[k];
            x[k] = 0.0;
            for &j in &stack[top..] {
                let j = j as usize;
                // L u = A[..k, k] with a unit L, and Uᵀ l = A[k, ..k].
                let u = x[j];
                let l = y[j] / diag[j];
                x[j] = 0.0;
                y[j] = 0.0;
                for p in ptr[j]..fill[j] {
                    let i = index[p] as usize;
                    x[i] -= lower[p] * u;
                    y[i] -= upper[p] * l;
                }
                d -= l * u;
                let p = fill[j];
                index[p] = k as u32;
                lower[p] = l;
                upper[p] = u;
                fill[j] += 1;
            }
            if d == 0.0 || !d.is_finite() {
                return None;
            }
            diag[k] = d;
        }
        Some(SparseLu {
            position,
            ptr,
            index,
            lower,
            upper,
            diag,
        })
    }

    /// The count of the unknowns.
    pub fn len(&self) -> usize {
        self.diag.len()
    }

    pub fn is_empty(&self) -> bool {
        self.diag.is_empty()
    }

    /// Solves `A x = b`, with `b` in `x` at the start. `work` has the length
    /// of `x`.
    pub fn solve(&self, x: &mut [f64], work: &mut [f64]) {
        let n = self.len();
        for (old, &new) in self.position.iter().enumerate() {
            work[new as usize] = x[old];
        }
        for j in 0..n {
            let v = work[j];
            if v != 0.0 {
                for p in self.ptr[j]..self.ptr[j + 1] {
                    work[self.index[p] as usize] -= self.lower[p] * v;
                }
            }
        }
        for j in (0..n).rev() {
            let mut v = work[j];
            for p in self.ptr[j]..self.ptr[j + 1] {
                v -= self.upper[p] * work[self.index[p] as usize];
            }
            work[j] = v / self.diag[j];
        }
        for (old, &new) in self.position.iter().enumerate() {
            x[old] = work[new as usize];
        }
    }

    /// The bytes of the factors of `n` unknowns with `total` entries in `L`.
    fn bytes(n: usize, total: usize) -> u64 {
        (n * 4 + (n + 1) * 8 + total * 20 + n * 8) as u64
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.position.capacity() * 4
            + self.ptr.capacity() * 8
            + self.index.capacity() * 4
            + (self.lower.capacity() + self.upper.capacity() + self.diag.capacity()) * 8)
            as u64
    }
}

/// The elimination tree of a matrix with a symmetric pattern, from its
/// columns (Liu 1986, with path compression).
fn etree<'a>(n: usize, col: impl Fn(usize) -> &'a [u32]) -> Vec<u32> {
    let mut parent = vec![NONE; n];
    let mut ancestor = vec![NONE; n];
    for k in 0..n {
        for &i in col(k) {
            let mut i = i as usize;
            while i < k {
                let next = ancestor[i];
                ancestor[i] = k as u32;
                if next == NONE {
                    parent[i] = k as u32;
                    break;
                }
                i = next as usize;
            }
        }
    }
    parent
}

/// The pattern of the row `k` of `L`: the nodes of the elimination tree on
/// the paths from the rows of the column `k` above the diagonal up to `k`,
/// in `stack[top..]`, each before its ancestors. Returns `top`.
fn ereach(col: &[u32], k: usize, parent: &[u32], mark: &mut [u32], stack: &mut [u32]) -> usize {
    let n = parent.len();
    let mut top = n;
    mark[k] = k as u32;
    for &i in col {
        let mut i = i as usize;
        if i >= k {
            continue;
        }
        let mut len = 0;
        while mark[i] != k as u32 {
            stack[len] = i as u32;
            len += 1;
            mark[i] = k as u32;
            i = parent[i] as usize;
        }
        while len > 0 {
            len -= 1;
            top -= 1;
            stack[top] = stack[len];
        }
    }
    top
}

/// A nested-dissection order of the unknowns of `rows` at `points`.
pub fn dissection_order(rows: &[Vec<(u32, f64)>], points: &[[f64; 3]]) -> Vec<u32> {
    let n = rows.len();
    let mut order = Vec::with_capacity(n);
    // The block of each unknown: the call that it belongs to now.
    let mut block = vec![0u32; n];
    let mut next = 1u32;
    // A block splits into two halves and a separator, which follows them in
    // the order.
    enum Task {
        Split(Vec<u32>, u32),
        Place(Vec<u32>),
    }
    // A dense row, such as the row of a large island, goes last, so that its
    // fill does not spread through the blocks (as in AMD, Amestoy et al.
    // 1996).
    let dense = |c: u32| rows[c as usize].len() > DENSE;
    let mut tasks = vec![
        Task::Place((0..n as u32).filter(|&c| dense(c)).collect()),
        Task::Split((0..n as u32).filter(|&c| !dense(c)).collect(), 0),
    ];
    for c in 0..n as u32 {
        if dense(c) {
            block[c as usize] = NONE;
        }
    }
    while let Some(task) = tasks.pop() {
        let (mut cells, id) = match task {
            Task::Place(cells) => {
                order.extend(cells);
                continue;
            }
            Task::Split(cells, id) => (cells, id),
        };
        if cells.len() <= LEAF {
            order.extend(cells);
            continue;
        }
        // The coordinate with the largest spread.
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &c in &cells {
            for a in 0..3 {
                lo[a] = lo[a].min(points[c as usize][a]);
                hi[a] = hi[a].max(points[c as usize][a]);
            }
        }
        let axis = (0..3)
            .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
            .unwrap_or(0);
        let half = cells.len() / 2;
        cells.select_nth_unstable_by(half, |&a, &b| {
            points[a as usize][axis]
                .total_cmp(&points[b as usize][axis])
                .then(a.cmp(&b))
        });
        let (left_id, right_id) = (next, next + 1);
        next += 2;
        for &c in &cells[..half] {
            block[c as usize] = left_id;
        }
        for &c in &cells[half..] {
            block[c as usize] = right_id;
        }
        // The separator: the unknowns of the left half that touch the
        // right half.
        let mut left = Vec::with_capacity(half);
        let mut separator = Vec::new();
        for &c in &cells[..half] {
            if rows[c as usize]
                .iter()
                .any(|&(j, _)| block[j as usize] == right_id)
            {
                separator.push(c);
            } else {
                left.push(c);
            }
        }
        for &c in &separator {
            block[c as usize] = id;
        }
        let right = cells[half..].to_vec();
        separator.sort_unstable();
        tasks.push(Task::Place(separator));
        tasks.push(Task::Split(right, right_id));
        tasks.push(Task::Split(left, left_id));
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    type Rows = Vec<Vec<(u32, f64)>>;

    /// A grid of `w` by `h` unknowns with the five-point stencil and an
    /// upwind term, as a matrix that is not symmetric.
    fn grid(w: usize, h: usize) -> (Rows, Vec<[f64; 3]>) {
        let mut rows = Vec::new();
        let mut points = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let mut row = vec![((y * w + x) as u32, 4.5)];
                if x > 0 {
                    row.push(((y * w + x - 1) as u32, -1.4));
                }
                if x + 1 < w {
                    row.push(((y * w + x + 1) as u32, -0.6));
                }
                if y > 0 {
                    row.push((((y - 1) * w + x) as u32, -1.0));
                }
                if y + 1 < h {
                    row.push((((y + 1) * w + x) as u32, -1.0));
                }
                rows.push(row);
                points.push([x as f64, y as f64, 0.0]);
            }
        }
        (rows, points)
    }

    fn apply(rows: &[Vec<(u32, f64)>], x: &[f64]) -> Vec<f64> {
        rows.iter()
            .map(|row| row.iter().map(|&(c, v)| v * x[c as usize]).sum())
            .collect()
    }

    #[test]
    fn the_order_holds_each_unknown_once() {
        let (rows, points) = grid(40, 30);
        let mut order = dissection_order(&rows, &points);
        order.sort_unstable();
        assert_eq!(order, (0..1200).collect::<Vec<u32>>());
    }

    #[test]
    fn the_solve_meets_the_system() {
        let (mut rows, points) = grid(50, 40);
        // A duplicate entry sums.
        rows[7].push((8, -0.1));
        rows[7][0].1 += 0.1;
        let lu = SparseLu::new(rows.clone(), points.clone(), u64::MAX).unwrap();
        let truth: Vec<f64> = (0..rows.len())
            .map(|i| ((i * 37) % 11) as f64 - 5.0)
            .collect();
        let mut x = apply(&rows, &truth);
        let mut work = vec![0.0; x.len()];
        lu.solve(&mut x, &mut work);
        for (a, b) in x.iter().zip(&truth) {
            assert!((a - b).abs() < 1e-10, "{a} {b}");
        }
    }

    #[test]
    fn the_factors_are_sparser_than_a_band() {
        let (rows, points) = grid(100, 100);
        let lu = SparseLu::new(rows.clone(), points.clone(), u64::MAX).unwrap();
        // A band of the width of the grid has 100 entries in each column.
        assert!(lu.index.len() < 30 * rows.len(), "{}", lu.index.len());
    }

    #[test]
    fn factors_over_the_limit_are_not_made() {
        let (rows, points) = grid(30, 30);
        let lu = SparseLu::new(rows.clone(), points.clone(), u64::MAX).unwrap();
        let bytes = lu.heap_bytes();
        assert_eq!(bytes, SparseLu::bytes(lu.len(), lu.index.len()));
        // The buffers of the factorization count too.
        assert!(SparseLu::new(rows.clone(), points.clone(), bytes).is_none());
        assert!(SparseLu::new(rows.clone(), points.clone(), 3 * bytes).is_some());
    }

    #[test]
    fn a_zero_pivot_gives_no_factors() {
        let rows = vec![vec![(0, 0.0), (1, 1.0)], vec![(0, 1.0), (1, 0.0)]];
        assert!(SparseLu::new(rows, vec![[0.0; 3], [1.0, 0.0, 0.0]], u64::MAX).is_none());
    }
}
