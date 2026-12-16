//! Tensor shapes (docs/builtins/tensor.md): what the checker accepts and the E220 it gives.

fn check(src: &str) -> Vec<(&'static str, String)> {
    marmot::check_source("t.marmot.ts", src).diags.iter().map(|d| (d.code, d.message.clone())).collect()
}

fn assert_clean(src: &str) {
    let got = check(src);
    assert!(got.is_empty(), "want no errors\n--- source ---\n{src}\n--- got --- {got:?}");
}

fn assert_shape_error(src: &str, message: &str) {
    let got = check(src);
    assert!(
        got.iter().any(|(c, m)| *c == "MARMOT-E220" && m == message),
        "want E220: {message}\n--- source ---\n{src}\n--- got --- {got:?}"
    );
    assert_eq!(got.len(), 1, "one error only: {got:?}");
}

/// The built-in module (the `tensor` functions, written in marmot) checks clean too.
#[test]
fn the_built_in_module_is_clean() {
    let src = "export function main(cli: Cli): Exit { const t = tensor.zeros(1, 1); return { code: 0, stdout: `${tensor.sum(t)}`, stderr: \"\" }; }";
    let read = |p: &str| if p == "t.marmot.ts" { Ok(src.to_string()) } else { Err("no".to_string()) };
    let prog = marmot::check_program("t.marmot.ts", &read).expect("loads");
    let all: Vec<String> = prog.diags.iter().flatten().map(|d| format!("{} {}", d.code, d.message)).collect();
    assert!(all.is_empty(), "{all:?}");
}

#[test]
fn static_shapes_are_checked() {
    assert_clean("function f(a: Tensor<[2, 3]>, b: Tensor<[3, 5]>): Tensor<[2, 5]> { return tensor.matmul(a, b); }");
    assert_clean(
        "function f(): Tensor<[2, 2]> {
           const a = tensor.from([1, 2, 3, 4, 5, 6], 2, 3);
           const b = tensor.from([1, 2, 3, 4, 5, 6], 3, 2);
           return tensor.matmul(a, b);
         }",
    );
    assert_shape_error(
        "function f(a: Tensor<[2, 3]>, b: Tensor<[4, 5]>): Tensor<[2, 5]> { return tensor.matmul(a, b); }",
        "tensor shape mismatch in tensor.matmul: the second argument is Tensor<[4, 5]>: axis 0 is 4 but 3 is needed (a·b needs the columns of a to equal the rows of b: an m×k matrix times a k×n matrix)",
    );
    assert_shape_error(
        "function f(a: Tensor<[2, 3]>, b: Tensor<[3, 5]>): Tensor<[5, 2]> { return tensor.matmul(a, b); }",
        "tensor shape mismatch: expected Tensor<[5, 2]>, got Tensor<[2, 5]>: axis 0 is 2 but 5 is needed",
    );
    assert_shape_error(
        "function f(a: Tensor<[2, 3]>, b: Tensor<[3, 2]>): Tensor<[2, 3]> { return tensor.add(a, b); }",
        "tensor shape mismatch in tensor.add: the second argument is Tensor<[3, 2]>: axis 0 is 3 but 2 is needed",
    );
    assert_shape_error(
        "function f(a: Tensor<[2, 3]>): number { return tensor.sum(tensor.zeros(2, 3)) + g(a); }
         function g(a: Tensor<[3]>): number { return 0; }",
        "tensor shape mismatch: expected Tensor<[3]>, got Tensor<[2, 3]>: it has 2 axes but 1 are needed",
    );
}

#[test]
fn a_literal_value_count_that_does_not_fit_is_found_when_the_program_runs_or_checks() {
    // sizes come from the literal arguments of `tensor.zeros` / `tensor.from`
    assert_shape_error(
        "function f(): Tensor<[3, 3]> { return tensor.zeros(2, 3); }",
        "tensor shape mismatch: expected Tensor<[3, 3]>, got Tensor<[2, 3]>: axis 0 is 2 but 3 is needed",
    );
}

#[test]
fn symbolic_sizes_are_one_size_per_call() {
    let layer = "function layer<N extends number>(x: Tensor<[N, 784]>, w: Tensor<[784, 10]>): Tensor<[N, 10]> {
                   return tensor.matmul(x, w);
                 }";
    assert_clean(&format!(
        "{layer}
         function run(): Tensor<[32, 10]> {{ return layer(tensor.zeros(32, 784), tensor.zeros(784, 10)); }}"
    ));
    assert_shape_error(
        &format!("{layer}\nfunction run(): Tensor<[32, 10]> {{ return layer(tensor.zeros(32, 785), tensor.zeros(784, 10)); }}"),
        "tensor shape mismatch in layer: the first argument is Tensor<[32, 785]>: axis 1 is 785 but 784 is needed",
    );
    // the symbolic size is the same name on both sides inside the function
    assert_shape_error(
        "function f<N extends number, M extends number>(x: Tensor<[N, 4]>, y: Tensor<[M, 4]>): Tensor<[N, 4]> {
           return tensor.add(x, y);
         }",
        "tensor shape mismatch in tensor.add: the second argument is Tensor<[M, 4]>: axis 0 is M but N is needed",
    );
}

#[test]
fn sizes_only_known_at_run_time_are_checked_when_the_program_runs() {
    // `n` is a variable: Tensor<[number, 4]>, accepted where [1, 4] is needed (a run-time check)
    assert_clean(
        "function row(x: Tensor<[1, 4]>): number { return tensor.get(x, 0, 0); }
         function f(n: int): number { return row(tensor.zeros(n, 4)); }",
    );
    // but not where the other sizes differ
    let got = check(
        "function row(x: Tensor<[1, 4]>): number { return tensor.get(x, 0, 0); }
         function f(n: int): number { return row(tensor.zeros(n, 5)); }",
    );
    assert!(got.iter().any(|(c, _)| *c == "MARMOT-E220"), "{got:?}");
}

#[test]
fn a_record_is_not_a_tensor_and_an_alias_is() {
    // only tensor.zeros / tensor.from make tensors: a record literal is not a claim about sizes
    let got = check("function f(): Tensor<[3, 3]> { return { data: new Float64Array(1), shape: [1] }; }");
    assert!(got.iter().any(|(c, _)| *c == "MARMOT-E201"), "{got:?}");
    assert_clean(
        "type Img = Tensor<[28, 28]>;
         function pixels(x: Img): number { return tensor.sum(x); }
         function f(): number { return pixels(tensor.zeros(28, 28)); }",
    );
    let got = check(
        "type Img = Tensor<[28, 28]>;
         function pixels(x: Img): number { return tensor.sum(x); }
         function f(): number { return pixels(tensor.zeros(28, 29)); }",
    );
    assert!(got.iter().any(|(c, _)| *c == "MARMOT-E220"), "{got:?}");
}

#[test]
fn bad_shape_types_and_names_are_refused() {
    for src in [
        "function f(a: Tensor<3>): number { return 0; }",
        "function f(a: Tensor<[-1, 3]>): number { return 0; }",
        "function f(a: Tensor<[1.5]>): number { return 0; }",
        "function f(a: Tensor<[K]>): number { return 0; }",
    ] {
        let got = check(src);
        assert!(!got.is_empty(), "want an error for {src}");
    }
    let got = check("function f(a: Tensor<[2, 3]>): number { return tensor.nope(a); }");
    assert!(got.iter().any(|(c, _)| *c == "MARMOT-E205"), "{got:?}");
}

#[test]
fn matmul_takes_float_arrays_of_one_kind() {
    assert_clean("function f(a: Float64Array, b: Float64Array): Float64Array { return simd.matmul(a, b, 2, 2, 2); }");
    assert_clean(
        "function f(a: Float32Array, b: Float32Array): Float32Array { return simd.matmulFast(a, b, 2, 2, 2); }",
    );
    for src in [
        "function f(a: Int32Array, b: Int32Array): Int32Array { return simd.matmul(a, b, 2, 2, 2); }",
        "function f(a: Float64Array, b: Float32Array): Float64Array { return simd.matmul(a, b, 2, 2, 2); }",
        "function f(a: Float64Array, b: Float64Array): Float64Array { return simd.matmul(a, b, 2, 2); }",
    ] {
        let got = check(src);
        assert!(!got.is_empty(), "want an error for {src}");
    }
}
