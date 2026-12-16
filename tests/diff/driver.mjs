// Runs a tests/diff program under Node: `node --experimental-transform-types driver.mjs file.marmot.ts`.
// The program's `main(cli)` returns { code, stdout, stderr } as marmot's `Exit`.
import { pathToFileURL } from "node:url";

// marmot's `simd.matmul` is defined as the triple loop of docs/builtins/simd.md: every element
// a left-to-right sum of products in doubles, stored once (rounded by the array kind). This
// is that loop with the two inner loops swapped (cache friendly, as a Node programmer would
// write it): each element still adds its products in the same order, so the bits are the
// same; tests/diff/matmul.marmot.ts also compares with the plain loop written in the program.
globalThis.simd = {
  matmul(a, b, m, k, n) {
    if (a.length !== m * k || b.length !== k * n) throw new RangeError("simd.matmul: sizes do not match");
    const acc = new Float64Array(m * n);
    for (let i = 0; i < m; i++) {
      for (let p = 0; p < k; p++) {
        const av = a[i * k + p];
        for (let j = 0; j < n; j++) acc[i * n + j] += av * b[p * n + j];
      }
    }
    const c = new a.constructor(m * n);
    for (let i = 0; i < m * n; i++) c[i] = acc[i];
    return c;
  },
};

// marmot's `tensor` namespace (docs/builtins/tensor.md) is defined by these functions: a tensor
// is { data: Float64Array, shape: number[] }, and every operation is the loop it is documented as.
const sizeOf = (t, i) => t.shape[i] ?? 0;
const sameShape = (op, a, b) => {
  if (a.shape.join() !== b.shape.join()) throw new Error(`tensor.${op}: shapes differ`);
};
globalThis.tensor = {
  zeros: (rows, cols) => ({ data: new Float64Array(rows * cols), shape: [rows, cols] }),
  from(values, rows, cols) {
    if (values.length !== rows * cols) throw new Error("tensor.from: wrong number of values");
    return { data: Float64Array.from(values), shape: [rows, cols] };
  },
  matmul(a, b) {
    if (sizeOf(a, 1) !== sizeOf(b, 0)) throw new Error("tensor.matmul: sizes do not fit");
    return { data: simd.matmul(a.data, b.data, sizeOf(a, 0), sizeOf(a, 1), sizeOf(b, 1)), shape: [sizeOf(a, 0), sizeOf(b, 1)] };
  },
  add: (a, b) => (sameShape("add", a, b), { data: a.data.map((x, i) => x + b.data[i]), shape: a.shape }),
  sub: (a, b) => (sameShape("sub", a, b), { data: a.data.map((x, i) => x - b.data[i]), shape: a.shape }),
  mul: (a, b) => (sameShape("mul", a, b), { data: a.data.map((x, i) => x * b.data[i]), shape: a.shape }),
  scale: (a, k) => ({ data: a.data.map((x) => x * k), shape: a.shape }),
  relu: (a) => ({ data: a.data.map((x) => Math.max(x, 0)), shape: a.shape }),
  addRow(a, row) {
    const m = sizeOf(a, 0), n = sizeOf(a, 1);
    if (n !== sizeOf(row, 1) || sizeOf(row, 0) !== 1) throw new Error("tensor.addRow: sizes do not fit");
    const out = new Float64Array(m * n);
    for (let i = 0; i < m; i++) for (let j = 0; j < n; j++) out[i * n + j] = a.data[i * n + j] + row.data[j];
    return { data: out, shape: [m, n] };
  },
  transpose(a) {
    const m = sizeOf(a, 0), n = sizeOf(a, 1);
    const out = new Float64Array(m * n);
    for (let i = 0; i < m; i++) for (let j = 0; j < n; j++) out[j * m + i] = a.data[i * n + j];
    return { data: out, shape: [n, m] };
  },
  argmax(a) {
    const m = sizeOf(a, 0), n = sizeOf(a, 1);
    const out = [];
    for (let i = 0; i < m; i++) {
      let best = 0;
      for (let j = 1; j < n; j++) if (a.data[i * n + j] > a.data[i * n + best]) best = j;
      out.push(best);
    }
    return out;
  },
  get(a, row, col) {
    if (row < 0 || col < 0 || row >= sizeOf(a, 0) || col >= sizeOf(a, 1)) throw new Error("tensor.get: outside");
    return a.data[row * sizeOf(a, 1) + col];
  },
  sum(a) {
    // four lanes, as simd.sum (docs/builtins/simd.md)
    const s = [0, 0, 0, 0];
    const full = Math.floor(a.data.length / 4) * 4;
    for (let i = 0; i < full; i += 4) for (let l = 0; l < 4; l++) s[l] += a.data[i + l];
    for (let i = full, l = 0; i < a.data.length; i++, l++) s[l] += a.data[i];
    return (s[0] + s[1]) + (s[2] + s[3]);
  },
};
// a few more of marmot's simd functions, as the elementwise loops they are defined as
Object.assign(globalThis.simd, {
  add: (a, b) => a.map((x, i) => x + b[i]),
  sub: (a, b) => a.map((x, i) => x - b[i]),
  mul: (a, b) => a.map((x, i) => x * b[i]),
  max: (a, b) => a.map((x, i) => Math.max(x, b[i])),
  scale: (a, k) => a.map((x) => x * k),
});


// `json` namespace and `fs` capability for programs that read and write files (tests/perf/json*):
// `json.encode` is a copy whose record keys are in name order (marmot's order); `json.decode`
// is JSON.parse (no type check: the perf programs only decode what they wrote).
const sorted = (x) =>
  Array.isArray(x) ? x.map(sorted)
  : x !== null && typeof x === "object" ? Object.fromEntries(Object.keys(x).sort().map((k) => [k, sorted(x[k])]))
  : x;
globalThis.json = {
  encode: sorted,
  stringify: (j) => JSON.stringify(j),
  decode(text) {
    try {
      return { kind: "ok", value: JSON.parse(text) };
    } catch {
      return { kind: "err", error: "invalid JSON" };
    }
  },
};
const nodeFs = await import("node:fs");
const fsShim = {
  readText(path) {
    try {
      return { kind: "ok", value: nodeFs.readFileSync(path, "utf8") };
    } catch {
      return { kind: "err", error: "NOT_FOUND" };
    }
  },
  writeText(path, text) {
    nodeFs.writeFileSync(path, text);
    return { kind: "ok", value: text.length };
  },
  // marmot's buffered synchronous writer: write/writeLine return the bytes added, end() the total
  createWriteStream(path, flags = "w") {
    let fd;
    try {
      fd = nodeFs.openSync(path, flags);
    } catch {
      return { kind: "err", error: "IO_ERROR" };
    }
    let chunks = [];
    let size = 0;
    let total = 0;
    const flush = () => {
      if (chunks.length) nodeFs.writeSync(fd, Buffer.concat(chunks));
      total += size;
      chunks = [];
      size = 0;
    };
    const put = (text) => {
      const b = Buffer.from(text);
      chunks.push(b);
      size += b.length;
      if (size >= 1 << 20) flush();
      return b.length;
    };
    return {
      kind: "ok",
      value: {
        write: put,
        writeLine: (text) => put(text + "\n"),
        end() {
          flush();
          nodeFs.closeSync(fd);
          return { kind: "ok", value: total };
        },
      },
    };
  },
  createAppendStream(path) {
    return fsShim.createWriteStream(path, "a");
  },
  readLines(path) {
    try {
      const lines = nodeFs.readFileSync(path, "utf8").split(/\r?\n/);
      if (lines[lines.length - 1] === "") lines.pop();
      return { kind: "ok", value: lines };
    } catch {
      return { kind: "err", error: "NOT_FOUND" };
    }
  },
};

const m = await import(pathToFileURL(process.argv[2]).href);
const r = m.main({ args: process.argv.slice(3), flags: new Map() }, fsShim);
process.stdout.write(r.stdout);
process.stderr.write(r.stderr);
process.exitCode = r.code;
