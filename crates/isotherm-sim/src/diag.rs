//! Temporary diagnostic sums, written when ISOTHERM_DIAG names a file.
use std::sync::Mutex;
pub const K: usize = 8;
pub static SUMS: Mutex<Vec<[f64; K]>> = Mutex::new(Vec::new());
pub fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ISOTHERM_DIAG").is_some())
}
pub fn add(n: usize, i: usize, k: usize, v: f64) {
    let mut s = SUMS.lock().unwrap();
    if s.len() != n {
        *s = vec![[0.0; K]; n];
    }
    s[i][k] += v;
}
pub fn dump() {
    let Some(path) = std::env::var_os("ISOTHERM_DIAG") else {
        return;
    };
    let mut s = SUMS.lock().unwrap();
    let mut out = String::from("cell\tsat\toro\tprecip\tevap\trh\tupslope\tq\tcount\n");
    for (i, r) in s.iter().enumerate() {
        let c = r[K - 1].max(1.0);
        out += &format!("{i}");
        for v in r.iter().take(K - 1) {
            out += &format!("\t{:.6}", v / c);
        }
        out += &format!("\t{}\n", r[K - 1]);
    }
    std::fs::write(path, out).unwrap();
    for r in s.iter_mut() {
        *r = [0.0; K];
    }
}
