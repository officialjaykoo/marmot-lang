//! Workers (`new Worker`, `postMessage`, `onmessage`, `receive`): what the checker accepts and
//! what it refuses with a fix. The worker modules are separate files.

use std::collections::HashMap;

fn check(files: &[(&str, &str)]) -> marmot::program::Program {
    let map: HashMap<String, String> = files.iter().map(|(p, s)| (p.to_string(), s.to_string())).collect();
    let read = |p: &str| map.get(p).cloned().ok_or_else(|| "missing".to_string());
    marmot::check_program(files[0].0, &read).expect("entry readable")
}

/// Error codes of every file (warnings left out).
fn codes(p: &marmot::program::Program) -> Vec<&'static str> {
    p.diags.iter().flatten().filter(|d| !d.warning).map(|d| d.code).collect()
}

const SQ: &str = "export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>): void {\n  self.postMessage(e.data * e.data);\n}\n";
const GET: &str = "export function onmessage(e: MessageEvent<string>, self: DedicatedWorkerGlobalScope<int>, net: Net): void {\n  self.postMessage(e.data.length);\n}\n";
const SUM: &str = "export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void {\n  const t = new Float64Array(e.data);\n  self.postMessage(t, [t.buffer]);\n}\n";
const SQ_URL: &str = "new Worker(new URL(\"./sq.marmot.ts\", import.meta.url), { type: \"module\" })";

/// A program with the worker modules; `body` is the body of `main(cli, net)`.
fn program(body: &str) -> marmot::program::Program {
    let main = format!("export function main(cli: Cli, net: Net): Exit {{\n{body}\n  return {{ code: 0, stdout: \"\", stderr: \"\" }};\n}}\n");
    check(&[("main.marmot.ts", &main), ("sq.marmot.ts", SQ), ("get.marmot.ts", GET), ("sum.marmot.ts", SUM)])
}

#[test]
fn workers_take_messages_and_send_events() {
    let p = program(&format!(
        r#"  const w = {SQ_URL};
  w.postMessage(2);
  const g = new Worker(new URL("./get.marmot.ts", import.meta.url), {{ type: "module" }}, net);
  g.postMessage("x");
  let n = 0;
  while (true) {{
    const ev = w.receive();
    if (ev === undefined) break;
    if (ev.type === "message") n += ev.data;
    else n -= ev.lineno;
  }}
  const s = new Worker(new URL("./sum.marmot.ts", import.meta.url).href, {{ type: "module" }});
  const t = new Float64Array(4);
  s.postMessage(t, [t.buffer]);
  s.postMessage(t, {{ transfer: [t.buffer] }});
  g.terminate();"#
    ));
    assert!(codes(&p).is_empty(), "{:?}", p.diags);
}

#[test]
fn worker_errors_have_fixes() {
    let cases: &[(&str, &str)] = &[
        // the module URL is the TS module form
        ("const w = new Worker(\"./sq.marmot.ts\", { type: \"module\" });", "MARMOT-E113"),
        ("const w = new Worker(new URL(\"./sq.marmot.ts\", import.meta.url));", "MARMOT-E113"),
        ("const w = new Worker(new URL(\"./sq.marmot.ts\", import.meta.url), { type: \"classic\" });", "MARMOT-E113"),
        // the worker module exports onmessage
        ("const w = new Worker(new URL(\"./none.marmot.ts\", import.meta.url), { type: \"module\" });", "MARMOT-E118"),
        // its capabilities are passed to new Worker, from ones the caller holds
        ("const g = new Worker(new URL(\"./get.marmot.ts\", import.meta.url), { type: \"module\" });", "MARMOT-E113"),
        // messages are typed
        (&format!("const w = {SQ_URL}; w.postMessage(\"a\");"), "MARMOT-E201"),
        // there is no event loop to run a handler
        (&format!("const w = {SQ_URL}; w.onmessage = (e: MessageEvent<int>) => {{}};"), "MARMOT-E109"),
        (&format!("const w = {SQ_URL}; w.addEventListener(\"message\", 1);"), "MARMOT-E205"),
        // a transfer list names `t.buffer` of local typed arrays, once each, in a statement
        ("const s = new Worker(new URL(\"./sum.marmot.ts\", import.meta.url), { type: \"module\" }); const t = new Float64Array(2); s.postMessage(t, [t.buffer, t.buffer]);", "MARMOT-E205"),
        ("const s = new Worker(new URL(\"./sum.marmot.ts\", import.meta.url), { type: \"module\" }); const t = new Float64Array(2); const x = [s.postMessage(t, [t.buffer])];", "MARMOT-E106"),
        // threads share no memory
        ("const b = new SharedArrayBuffer(8);", "MARMOT-E108"),
        ("const n = Atomics.load(1, 0);", "MARMOT-E108"),
        // a transferred array another name still holds would read differently than in TS
        ("const s = new Worker(new URL(\"./sum.marmot.ts\", import.meta.url), { type: \"module\" }); const t = new Float64Array(2); const u = t; s.postMessage(t, [t.buffer]); const n = u.length;", "MARMOT-E217"),
    ];
    for (body, code) in cases {
        let got = codes(&program(body));
        assert!(got.contains(code), "want {code} for {body}, got {got:?}");
    }
}

#[test]
fn only_clonable_data_crosses_threads() {
    let cases: &[(&str, &str)] = &[
        ("export function onmessage(e: MessageEvent<Fs>): void {}\n", "MARMOT-E201"),
        ("class P { constructor(readonly x: int) {} }\nexport function onmessage(e: MessageEvent<P>): void {}\n", "MARMOT-E201"),
        ("export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<(n: int) => int>): void {}\n", "MARMOT-E201"),
        // the handler's shape
        ("export function onmessage(e: int): void {}\n", "MARMOT-E113"),
        ("export function onmessage(e: MessageEvent<int>): int { return 0; }\n", "MARMOT-E113"),
        // the received array is shared with `e.data` when `e` is read again (TS sees the change there)
        ("export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void { const t = e.data; t[0] = 1; self.postMessage(e.data); }\n", "MARMOT-E217"),
        ("export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void { for (let i = 0; i < 2; i++) { const t = e.data; t[0] = t[0] + 1; } }\n", "MARMOT-E217"),
    ];
    for (w, code) in cases {
        let main = "export function main(cli: Cli): Exit {\n  const w = new Worker(new URL(\"./w.marmot.ts\", import.meta.url), { type: \"module\" });\n  return { code: 0, stdout: \"\", stderr: \"\" };\n}\n";
        let got = codes(&check(&[("main.marmot.ts", main), ("w.marmot.ts", w)]));
        assert!(got.contains(code), "want {code} for {w}, got {got:?}");
    }
    // a worker cannot be forged from a record
    let main = "function f(w: Worker<int, int>): void { w.postMessage(1); }\nexport function main(cli: Cli): Exit {\n  f({ id: 0 });\n  return { code: 0, stdout: \"\", stderr: \"\" };\n}\n";
    assert!(codes(&check(&[("main.marmot.ts", main)])).contains(&"MARMOT-E201"));
}

#[test]
fn a_worker_that_starts_itself_is_recursion() {
    let w = "export function onmessage(e: MessageEvent<int>): void {\n  const w = new Worker(new URL(\"./w.marmot.ts\", import.meta.url), { type: \"module\" });\n  w.postMessage(e.data);\n}\n";
    let main = "export function main(cli: Cli): Exit {\n  const w = new Worker(new URL(\"./w.marmot.ts\", import.meta.url), { type: \"module\" });\n  return { code: 0, stdout: \"\", stderr: \"\" };\n}\n";
    let got = codes(&check(&[("main.marmot.ts", main), ("w.marmot.ts", w)]));
    assert!(got.contains(&"MARMOT-E401"), "{got:?}");
    // and a module-level const cannot start one
    let main = "const W = new Worker(new URL(\"./sq.marmot.ts\", import.meta.url), { type: \"module\" });\nexport function main(cli: Cli): Exit {\n  return { code: 0, stdout: \"\", stderr: \"\" };\n}\n";
    let got = codes(&check(&[("main.marmot.ts", main), ("sq.marmot.ts", SQ)]));
    assert!(got.contains(&"MARMOT-E114"), "{got:?}");
}

/// A handler only workers run owns its event: `const t = e.data;` read once may be changed in
/// place and transferred back without a copy. Called directly, the caller still holds the event.
#[test]
fn a_worker_owns_the_event_it_gets() {
    let w = "export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void {\n  const t = e.data;\n  for (let i = 0; i < t.length; i++) {\n    t[i] = t[i] * 2;\n  }\n  self.postMessage(t, [t.buffer]);\n}\n";
    let start = "  const w = new Worker(new URL(\"./w.marmot.ts\", import.meta.url), { type: \"module\" });\n";
    let main = format!(
        "export function main(cli: Cli): Exit {{\n{start}  return {{ code: 0, stdout: \"\", stderr: \"\" }};\n}}\n"
    );
    let got = codes(&check(&[("main.marmot.ts", &main), ("w.marmot.ts", w)]));
    assert!(got.is_empty(), "{got:?}");
    let main = format!(
        "import {{ onmessage }} from \"./w.marmot.ts\";\nfunction direct(s: DedicatedWorkerGlobalScope<Float64Array>): void {{\n  const a = new Float64Array(2);\n  onmessage({{ data: a, type: \"message\" }}, s);\n}}\nexport function main(cli: Cli): Exit {{\n{start}  return {{ code: 0, stdout: \"\", stderr: \"\" }};\n}}\n"
    );
    let got = codes(&check(&[("main.marmot.ts", &main), ("w.marmot.ts", w)]));
    assert!(got.contains(&"MARMOT-E217"), "{got:?}");
    // the parent owns what `receive` gives: its `data`, read once, may be changed
    let take = |extra: &str| {
        format!(
            "export function main(cli: Cli): Exit {{\n{start}  let buf = new Float64Array(2);\n  while (true) {{\n    w.postMessage(buf, [buf.buffer]);\n    const e = w.receive();\n    if (e === undefined || e.type === \"error\") break;\n    buf = e.data;\n    buf[0] = 1;\n{extra}  }}\n  return {{ code: 0, stdout: \"\", stderr: \"\" }};\n}}\n"
        )
    };
    let got = codes(&check(&[("main.marmot.ts", &take("")), ("w.marmot.ts", w)]));
    assert!(got.is_empty(), "{got:?}");
    let got = codes(&check(&[("main.marmot.ts", &take("    const n = e.data.length;\n")), ("w.marmot.ts", w)]));
    assert!(got.contains(&"MARMOT-E217"), "{got:?}");
}
