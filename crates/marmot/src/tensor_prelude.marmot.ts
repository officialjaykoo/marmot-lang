// The `tensor` namespace and the `Tensor<[R, C]>` type, written in marmot itself. A tensor is
// a record `{ data, shape }` (row-major doubles and the size of each axis); the type argument
// is only for the checker: `Tensor<[M, K]>` times `Tensor<[K, N]>` is `Tensor<[M, N]>`, and
// the checker refuses two `K`s that differ. Sizes the checker could not see (`number` in the
// type) are checked here, when the program runs. `tensor.f(…)` calls `tensor$f`.
export type Tensor<S> = { data: Float64Array; shape: int[] };

function size(t: { shape: int[] }, axis: int): int {
  return t.shape[axis] ?? 0;
}

export function tensor$zeros<R, C>(rows: int, cols: int): Tensor<[R, C]> {
  return { data: new Float64Array(rows * cols), shape: [rows, cols] };
}

export function tensor$from<R, C>(values: number[], rows: int, cols: int): Tensor<[R, C]> {
  if (values.length !== rows * cols) {
    throw new Error(`tensor.from: ${values.length} values for a ${rows}x${cols} tensor`);
  }
  return { data: Float64Array.from(values), shape: [rows, cols] };
}

export function tensor$matmul<M, K, N>(a: Tensor<[M, K]>, b: Tensor<[K, N]>): Tensor<[M, N]> {
  const m = size(a, 0);
  const k = size(a, 1);
  const n = size(b, 1);
  if (k !== size(b, 0)) {
    throw new Error(`tensor.matmul: ${m}x${k} times ${size(b, 0)}x${n}: ${k} is not ${size(b, 0)}`);
  }
  return { data: simd.matmul(a.data, b.data, m, k, n), shape: [m, n] };
}

export function tensor$matmulFast<M, K, N>(a: Tensor<[M, K]>, b: Tensor<[K, N]>): Tensor<[M, N]> {
  const m = size(a, 0);
  const k = size(a, 1);
  const n = size(b, 1);
  if (k !== size(b, 0)) {
    throw new Error(`tensor.matmulFast: ${m}x${k} times ${size(b, 0)}x${n}: ${k} is not ${size(b, 0)}`);
  }
  return { data: simd.matmulFast(a.data, b.data, m, k, n), shape: [m, n] };
}

function sameShape(op: string, a: { shape: int[] }, b: { shape: int[] }): void {
  if (a.shape.join() !== b.shape.join()) {
    throw new Error(`tensor.${op}: shapes [${a.shape.join(", ")}] and [${b.shape.join(", ")}] differ`);
  }
}

export function tensor$add<S>(a: Tensor<S>, b: Tensor<S>): Tensor<S> {
  sameShape("add", a, b);
  return { data: simd.add(a.data, b.data), shape: a.shape };
}

export function tensor$sub<S>(a: Tensor<S>, b: Tensor<S>): Tensor<S> {
  sameShape("sub", a, b);
  return { data: simd.sub(a.data, b.data), shape: a.shape };
}

export function tensor$mul<S>(a: Tensor<S>, b: Tensor<S>): Tensor<S> {
  sameShape("mul", a, b);
  return { data: simd.mul(a.data, b.data), shape: a.shape };
}

export function tensor$scale<S>(a: Tensor<S>, k: number): Tensor<S> {
  return { data: simd.scale(a.data, k), shape: a.shape };
}

export function tensor$relu<S>(a: Tensor<S>): Tensor<S> {
  return { data: simd.maximum(a.data, new Float64Array(a.data.length)), shape: a.shape };
}

// adds the one row `row` (1 x N) to every row of `a` (M x N): a bias
export function tensor$addRow<M, N>(a: Tensor<[M, N]>, row: Tensor<[1, N]>): Tensor<[M, N]> {
  const m = size(a, 0);
  const n = size(a, 1);
  if (n !== size(row, 1) || size(row, 0) !== 1) {
    throw new Error(`tensor.addRow: ${m}x${n} and ${size(row, 0)}x${size(row, 1)} do not fit`);
  }
  const out = new Float64Array(m * n);
  for (let i = 0; i < m; i++) {
    for (let j = 0; j < n; j++) {
      out[i * n + j] = (a.data[i * n + j] ?? 0) + (row.data[j] ?? 0);
    }
  }
  return { data: out, shape: [m, n] };
}

export function tensor$transpose<M, N>(a: Tensor<[M, N]>): Tensor<[N, M]> {
  const m = size(a, 0);
  const n = size(a, 1);
  const out = new Float64Array(m * n);
  for (let i = 0; i < m; i++) {
    for (let j = 0; j < n; j++) {
      out[j * m + i] = a.data[i * n + j] ?? 0;
    }
  }
  return { data: out, shape: [n, m] };
}

// the column of the largest value in each row (the first one on a tie)
export function tensor$argmax<M, N>(a: Tensor<[M, N]>): int[] {
  const m = size(a, 0);
  const n = size(a, 1);
  const out: int[] = [];
  for (let i = 0; i < m; i++) {
    let best = 0;
    for (let j = 1; j < n; j++) {
      if ((a.data[i * n + j] ?? 0) > (a.data[i * n + best] ?? 0)) best = j;
    }
    out.push(best);
  }
  return out;
}

export function tensor$get<M, N>(a: Tensor<[M, N]>, row: int, col: int): number {
  if (row < 0 || col < 0 || row >= size(a, 0) || col >= size(a, 1)) {
    throw new Error(`tensor.get: [${row}, ${col}] is outside ${size(a, 0)}x${size(a, 1)}`);
  }
  return a.data[row * size(a, 1) + col] ?? 0;
}

export function tensor$sum<S>(a: Tensor<S>): number {
  return simd.sum(a.data);
}

// where the checker found a tensor whose sizes it could not see (`number` in its type) used
// as one with fixed sizes: the sizes are checked here (-1 = any size)
export function tensor$check<S>(t: Tensor<S>, dims: int[]): Tensor<S> {
  if (t.shape.length !== dims.length) {
    throw new Error(`tensor: expected ${dims.length} axes but the tensor has shape [${t.shape.join(", ")}]`);
  }
  for (let i = 0; i < dims.length; i++) {
    const want = dims[i] ?? -1;
    if (want >= 0 && want !== (t.shape[i] ?? -2)) {
      throw new Error(`tensor: expected size ${want} on axis ${i} but the tensor has shape [${t.shape.join(", ")}]`);
    }
  }
  return t;
}
