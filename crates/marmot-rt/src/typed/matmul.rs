use super::*;

// ---------- simd.matmul / simd.matmulFast: matrix product of row-major typed arrays ----------
//
// `simd.matmul(a, b, m, k, n)` (`a` is m×k, `b` is k×n, result m×n) gives exactly what this TS
// loop gives, bit for bit, on every computer:
//
//     for (i) for (j) { let s = 0; for (p = 0; p < k; p++) s += a[i*k+p] * b[p*n+j]; c[i*n+j] = s; }
//
// Each output element is summed in doubles, `p` ascending, one multiply then one add (no fused
// multiply-add), and converted once on store (`Float32Array` rounds like `Math.fround`). The
// kernel below keeps that order for every element but computes a 4×8 block of outputs at once
// over the whole `p` range, so `b` rows are loaded once for four rows of `a` and the inner loop
// is vector code; `pulp` runs the same code compiled for the best vector unit the CPU has
// (AVX2 …) — wider registers change speed, never the arithmetic. Rust never fuses `x * y + z`.
//
// `simd.matmulFast` hands the product to the `gemm` crate (blocking, FMA, runtime CPU
// dispatch): 3–4x faster again, but the last bits of each element depend on the CPU, so it is
// not what the TS loop gives. It is its own name for that reason.

const MR: usize = 4;
const NR: usize = 8;

/// `c = a·b` in the order of the TS loop above.
#[inline(always)]
fn exact(a: &[f64], b: &[f64], c: &mut [f64], m: usize, k: usize, n: usize) {
    let mut i = 0;
    while i + MR <= m {
        let mut j = 0;
        while j + NR <= n {
            let mut acc = [[0.0f64; NR]; MR];
            for p in 0..k {
                let brow = &b[p * n + j..p * n + j + NR];
                for (r, row) in acc.iter_mut().enumerate() {
                    let av = a[(i + r) * k + p];
                    for (x, y) in row.iter_mut().zip(brow) {
                        *x += av * y;
                    }
                }
            }
            for (r, row) in acc.iter().enumerate() {
                c[(i + r) * n + j..(i + r) * n + j + NR].copy_from_slice(row);
            }
            j += NR;
        }
        // the columns left over
        for r in 0..MR {
            for jj in j..n {
                c[(i + r) * n + jj] = dot_at(a, b, (i + r) * k, jj, k, n);
            }
        }
        i += MR;
    }
    // the rows left over
    for r in i..m {
        for jj in 0..n {
            c[r * n + jj] = dot_at(a, b, r * k, jj, k, n);
        }
    }
}

#[inline(always)]
fn dot_at(a: &[f64], b: &[f64], arow: usize, j: usize, k: usize, n: usize) -> f64 {
    let mut s = 0.0f64;
    for p in 0..k {
        s += a[arow + p] * b[p * n + j];
    }
    s
}

struct Exact<'a> {
    a: &'a [f64],
    b: &'a [f64],
    c: &'a mut [f64],
    dims: (usize, usize, usize),
}

impl pulp::WithSimd for Exact<'_> {
    type Output = ();
    #[inline(always)]
    fn with_simd<S: pulp::Simd>(self, _simd: S) {
        let (m, k, n) = self.dims;
        exact(self.a, self.b, self.c, m, k, n);
    }
}

fn dims(x: &TaObj, y: &TaObj, m: i64, k: i64, n: i64, what: &str) -> (usize, usize, usize) {
    if m < 0 || k < 0 || n < 0 {
        range_error(&format!("simd.{what}: negative size ({m}, {k}, {n})"));
    }
    let (m, k, n) = (m as usize, k as usize, n as usize);
    if x.len != m.saturating_mul(k) || y.len != k.saturating_mul(n) {
        range_error(&format!(
            "simd.{what}: a has {} elements and b has {}, but {m}x{k} times {k}x{n} needs {} and {}",
            x.len,
            y.len,
            m.saturating_mul(k),
            k.saturating_mul(n)
        ));
    }
    (m, k, n)
}

/// The elements as doubles (a `Float64Array` is used in place).
fn as_f64s(o: &TaObj) -> std::borrow::Cow<'_, [f64]> {
    match f64s(o) {
        Some(s) => std::borrow::Cow::Borrowed(s),
        None => std::borrow::Cow::Owned((0..o.len).map(|i| o.get(i)).collect()),
    }
}

/// `simd.matmul(a, b, m, k, n)` (`fast` 0) and `simd.matmulFast` (`fast` 1): a new `m * n`
/// typed array of a's kind (both inputs borrowed; the checker allows only the float kinds).
#[no_mangle]
pub extern "C" fn marmot_simd_matmul(a: V, b: V, m: i64, k: i64, n: i64, fast: i64) -> V {
    let (x, y) = (ta(a), ta(b));
    let what = if fast == 1 { "matmulFast" } else { "matmul" };
    let (m, k, n) = dims(x, y, m, k, n, what);
    let mut out = TaObj::new(x.kind(), m * n);
    if fast == 1 {
        fast_product(x, y, &mut out, (m, k, n));
        return new_ta(out);
    }
    let (pa, pb) = (as_f64s(x), as_f64s(y));
    match f64s_mut(&mut out) {
        Some(c) => pulp::Arch::new().dispatch(Exact { a: &pa, b: &pb, c, dims: (m, k, n) }),
        None => {
            let mut c = vec![0.0f64; m * n];
            pulp::Arch::new().dispatch(Exact { a: &pa, b: &pb, c: &mut c, dims: (m, k, n) });
            for (i, v) in c.iter().enumerate() {
                out.put(i, *v);
            }
        }
    }
    new_ta(out)
}

fn fast_product(x: &TaObj, y: &TaObj, out: &mut TaObj, (m, k, n): (usize, usize, usize)) {
    if m * n == 0 {
        return;
    }
    if x.kind() == Kind::F64 {
        let (pa, pb) = (as_f64s(x), as_f64s(y));
        let c = f64s_mut(out).unwrap_or_default();
        // SAFETY: `pa` is m*k, `pb` is k*n and `c` is m*n doubles (checked by `dims`), all
        // row-major (column stride 1, row stride the row length); `c` is not read (beta 0).
        unsafe {
            gemm::gemm::<f64>(
                m,
                n,
                k,
                c.as_mut_ptr(),
                1,
                n as isize,
                false,
                pa.as_ptr(),
                1,
                k as isize,
                pb.as_ptr(),
                1,
                n as isize,
                0.0,
                1.0,
                false,
                false,
                false,
                gemm::Parallelism::None,
            );
        }
    } else {
        let pa: Vec<f32> = (0..x.len).map(|i| x.get(i) as f32).collect();
        let pb: Vec<f32> = (0..y.len).map(|i| y.get(i) as f32).collect();
        let mut c = vec![0.0f32; m * n];
        // SAFETY: as above, with `f32`s.
        unsafe {
            gemm::gemm::<f32>(
                m,
                n,
                k,
                c.as_mut_ptr(),
                1,
                n as isize,
                false,
                pa.as_ptr(),
                1,
                k as isize,
                pb.as_ptr(),
                1,
                n as isize,
                0.0,
                1.0,
                false,
                false,
                false,
                gemm::Parallelism::None,
            );
        }
        for (i, v) in c.iter().enumerate() {
            out.put(i, f64::from(*v));
        }
    }
}
