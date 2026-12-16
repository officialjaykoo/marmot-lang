# tensor: matrices whose sizes the checker knows (marmot)

`tensor` and the type `Tensor<[R, C]>` are marmot additions in TS shape: the type is a TS tuple type of numbers (`tsc` accepts and checks it the same way), and `tensor.f(…)` is an ordinary call. A tensor is a record `{ data: Float64Array; shape: number[] }` (row-major doubles; the size of each axis). The numbers inside `Tensor<[…]>` exist only for the checker, so a shape mismatch is a compile error (E220) with the axis that differs, and nothing is carried at run time except `shape`.

```ts
function layer<N extends number>(x: Tensor<[N, 784]>, w: Tensor<[784, 128]>, b: Tensor<[1, 128]>): Tensor<[N, 128]> {
  return tensor.relu(tensor.addRow(tensor.matmul(x, w), b));
}
const w = tensor.zeros(784, 128);             // Tensor<[784, 128]> (sizes are the literal arguments)
const y: Tensor<[32, 128]> = layer(tensor.zeros(32, 784), w, tensor.zeros(1, 128));
```

## Sizes in the type

In `Tensor<[a, b, …]>` each size is one of:

| Written | Means |
|---|---|
| `784` | exactly 784 (a whole number 0 or more) |
| `N` | a type parameter (`function f<N extends number>(…)`, `extends number` is the form TS needs): the same size everywhere `N` appears in one call, whatever it is |
| `number` | a size only known when the program runs |
| `S` (a bare parameter, `Tensor<S>`) | any shape; every `Tensor<S>` of one call has the same shape |

- `tensor.zeros(r, c)` and `tensor.from(values, r, c)` take their sizes from literal arguments (`Tensor<[2, 3]>`); a non-literal size (`tensor.zeros(n, 4)`) is `number`: `Tensor<[number, 4]>`.
- **Run-time narrowing:** a `Tensor<[number, 4]>` is accepted where `Tensor<[1, 4]>` is needed; the compiler inserts a check of the sizes there, and the program stops (an uncaught `Error`: `tensor: expected size 1 on axis 0 but the tensor has shape [2, 4]`) if they differ. In the other direction (`Tensor<[1, 4]>` where `Tensor<[number, 4]>` is wanted) nothing is needed. A size that is only known at run time cannot be passed where a *name* `N` must match another size; use a fixed size or `number` in the parameter type.
- Sizes are not narrowed by `if (x.shape[0] === 784)`; use the parameter type (as above) or `tensor.from` with the size. (Not done: it needs value-dependent types in the checker and gave less than the rules above.)

## Functions

| Call | Type | The same as (loop) |
|---|---|---|
| `tensor.zeros(r, c)` | `Tensor<[R, C]>` | `{ data: new Float64Array(r * c), shape: [r, c] }` |
| `tensor.from(values, r, c)` | `Tensor<[R, C]>` | `Float64Array.from(values)` (stops if `values.length !== r * c`) |
| `tensor.matmul(a, b)` | `Tensor<[M, K]>`, `Tensor<[K, N]>` → `Tensor<[M, N]>` | [`simd.matmul`](simd.md): bit-exact with the triple loop |
| `tensor.matmulFast(a, b)` | the same | `simd.matmulFast`: faster, last bits depend on the CPU |
| `tensor.add(a, b)`, `sub`, `mul` | `Tensor<S>`, `Tensor<S>` → `Tensor<S>` | `a[i] + b[i]` … for every element (same shape) |
| `tensor.scale(a, k)` | `Tensor<S>` → `Tensor<S>` | `a[i] * k` |
| `tensor.relu(a)` | `Tensor<S>` → `Tensor<S>` | `Math.max(a[i], 0)` |
| `tensor.addRow(a, row)` | `Tensor<[M, N]>`, `Tensor<[1, N]>` → `Tensor<[M, N]>` | `a[i][j] + row[0][j]` (a bias) |
| `tensor.transpose(a)` | `Tensor<[M, N]>` → `Tensor<[N, M]>` | `out[j][i] = a[i][j]` |
| `tensor.argmax(a)` | `Tensor<[M, N]>` → `int[]` | the column of the largest value in each row (the first on a tie) |
| `tensor.get(a, i, j)` | `Tensor<[M, N]>` → `number` | `a[i][j]` (stops outside) |
| `tensor.sum(a)` | `Tensor<S>` → `number` | `simd.sum(a.data)` (four lanes) |

Fields: `t.data` (`Float64Array`) and `t.shape` (`int[]`). To use a typed array of another kind or write a loop yourself, work on `t.data` (`t.data[i * cols + j]`) and build the result with `{ data, shape: [r, c] }` where a `Tensor<[R, C]>` is expected only if you also say the sizes (a record literal is not a `Tensor<[3, 4]>` to the checker: use `tensor.from(values, 3, 4)`).

Results are the same as Node's: the file `tests/diff/driver.mjs` defines `tensor` (and `simd.matmul`) for Node with these loops, and `tests/diff/tensor.marmot.ts` compares the outputs. A function used with `tensor.` needs nothing imported; the module behind it is added to the program that mentions `tensor.` or `Tensor<` (`crates/marmot/src/tensor_prelude.marmot.ts`).

## Errors

E220 (`marmot explain E220`): the message says which argument and axis differ; where transposing a matrix would make the shapes fit, the fix is `tensor.transpose(…)` (marked as a guess).

```
error[MARMOT-E220]: tensor shape mismatch in tensor.matmul: the second argument is Tensor<[4, 5]>: axis 0 is 4 but 3 is needed (a·b needs the columns of a to equal the rows of b: an m×k matrix times a k×n matrix)
```

## Not here

Rank-3+ products and broadcasting (only `addRow`), `reshape`, slicing/views (values are never shared), integer or `Float32Array` tensors (use `simd.matmul` on typed arrays), training (no gradients), values from sizes written as expressions (`Tensor<[N + 1, 3]>`).
