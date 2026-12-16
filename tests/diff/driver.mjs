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

// a few more of marmot's simd functions, as the elementwise loops they are defined as
Object.assign(globalThis.simd, {
  add: (a, b) => a.map((x, i) => x + b[i]),
  sub: (a, b) => a.map((x, i) => x - b[i]),
  mul: (a, b) => a.map((x, i) => x * b[i]),
  minimum: (a, b) => a.map((x, i) => Math.min(x, b[i])),
  maximum: (a, b) => a.map((x, i) => Math.max(x, b[i])),
  // not the TS order (CPU dependent in marmot): a plain left-to-right sum
  sumFast: (a) => a.reduce((s, x) => s + x, 0),
  scale: (a, k) => a.map((x) => x * k),
});


// `json` namespace and `fs` capability for programs that read and write files (tests/perf/json*):
// `json.encode` is a copy whose record keys are in name order (marmot's order); `json.decode`
// is JSON.parse (no type check: the perf programs only decode what they wrote).
const sorted = (x) =>
  Array.isArray(x) ? x.map(sorted)
  : x !== null && typeof x === "object" ? Object.fromEntries(Object.keys(x).sort().map((k) => [k, sorted(x[k])]))
  : x;
// marmot's `list.sortByKey`: stable, the key computed once per element
globalThis.list = {
  sortByKey: (xs, key) =>
    xs
      .map((x) => [key(x), x])
      .sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
      .map((p) => p[1]),
};
// marmot's `BitSet`: a fixed number of bits (a Uint32Array here); `set` is a statement on a local
// in marmot (a value), so a plain in-place change gives the same result in Node
globalThis.BitSet = class BitSet {
  constructor(n, initial = false) {
    if (!Number.isInteger(n) || n < 0) throw new RangeError(`Invalid BitSet length: ${n}`);
    this.length = n;
    this.w = new Int32Array(Math.ceil(n / 32)).fill(initial ? -1 : 0);
    if (initial && n % 32) this.w[this.w.length - 1] = (1 << (n % 32)) - 1;
  }
  #check(i) {
    if (!Number.isInteger(i) || i < 0 || i >= this.length) throw new RangeError(`BitSet position ${i} outside 0..${this.length}`);
  }
  get(i) {
    this.#check(i);
    return ((this.w[i >> 5] >>> (i & 31)) & 1) === 1;
  }
  set(i, b) {
    this.#check(i);
    if (b) this.w[i >> 5] |= 1 << (i & 31);
    else this.w[i >> 5] &= ~(1 << (i & 31));
  }
  countOnes() {
    let c = 0;
    for (let x of this.w) {
      x = x - ((x >>> 1) & 0x55555555);
      x = (x & 0x33333333) + ((x >>> 2) & 0x33333333);
      c += (((x + (x >>> 4)) & 0x0f0f0f0f) * 0x01010101) >>> 24;
    }
    return c;
  }
  clone() {
    const b = new BitSet(this.length);
    b.w.set(this.w);
    return b;
  }
};
globalThis.json = {
  encode: sorted,
  toString: (j) => JSON.stringify(j),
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
  readToString(path) {
    try {
      return { kind: "ok", value: nodeFs.readFileSync(path, "utf8") };
    } catch {
      return { kind: "err", error: "NOT_FOUND" };
    }
  },
  writeString(path, text) {
    nodeFs.writeFileSync(path, text);
    return { kind: "ok", value: text.length };
  },
  // marmot's buffered synchronous writer: writeStr/writeLine return the bytes added, finish() the total
  createWriter(path, flags = "w") {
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
        writeStr: put,
        writeLine: (text) => put(text + "\n"),
        finish() {
          flush();
          nodeFs.closeSync(fd);
          return { kind: "ok", value: total };
        },
      },
    };
  },
  appendWriter(path) {
    return fsShim.createWriter(path, "a");
  },
  lines(path) {
    try {
      const lines = nodeFs.readFileSync(path, "utf8").split(/\r?\n/);
      if (lines[lines.length - 1] === "") lines.pop();
      return { kind: "ok", value: lines };
    } catch {
      return { kind: "err", error: "NOT_FOUND" };
    }
  },
};

// Workers: Node has no global `Worker` with marmot's `w.receive()` (a parent without an event loop
// reads the worker's events itself). This one runs the worker module's `onmessage` at once on
// the same thread, with `structuredClone` (and its transfer list) for every message: the events
// come in the same order as from a real worker, and copies and detached arrays are Node's own.
// The worker modules are the `new URL("…", import.meta.url)` of the program, imported here first.
const mainUrl = pathToFileURL(process.argv[2]).href;
const workerModules = new Map();
for (const [, rel] of nodeFs.readFileSync(process.argv[2], "utf8").matchAll(/new URL\("([^"]+)", import\.meta\.url\)/g)) {
  const href = new URL(rel, mainUrl).href;
  if (!workerModules.has(href)) workerModules.set(href, await import(href));
}
const transferList = (t) => (t === undefined ? [] : Array.isArray(t) ? t : (t.transfer ?? []));
globalThis.Worker = class Worker {
  #onmessage;
  #caps;
  #events = [];
  #ended = false;
  constructor(url, options, ...caps) {
    const href = typeof url === "string" ? url : url.href;
    if (options?.type !== "module") throw new TypeError("module workers only");
    this.#onmessage = workerModules.get(href).onmessage;
    this.#caps = caps;
  }
  postMessage(msg, transfer) {
    const data = structuredClone(msg, { transfer: transferList(transfer) });
    if (this.#ended) return;
    let closing = false;
    const self = {
      postMessage: (out, t) => {
        this.#events.push({ data: structuredClone(out, { transfer: transferList(t) }), type: "message" });
      },
      close: () => {
        closing = true;
      },
    };
    try {
      this.#onmessage({ data, type: "message" }, self, ...this.#caps);
    } catch (err) {
      this.#events.push({ colno: 0, filename: "", lineno: 0, message: `Uncaught ${String(err)}`, type: "error" });
      closing = true;
    }
    if (closing) this.#ended = true;
  }
  receive() {
    return this.#events.shift();
  }
  terminate() {
    this.#ended = true;
    this.#events.length = 0;
  }
};

const m = await import(pathToFileURL(process.argv[2]).href);
const r = m.main({ args: process.argv.slice(3), flags: new Map() }, fsShim);
process.stdout.write(r.stdout);
process.stderr.write(r.stderr);
process.exitCode = r.code;
