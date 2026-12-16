// The C boundary with awkward values: every answer is a valid marmot value.
declare function bad_utf8(ffi: Ffi): string;
declare function null_str(ffi: Ffi): string;
declare function empty_str(ffi: Ffi): string;
declare function bool_two(ffi: Ffi): boolean;
declare function bool_zero_junk(ffi: Ffi): boolean;
declare function from_bool(ffi: Ffi, b: boolean): int;
declare function nan_d(ffi: Ffi): float;
declare function inf_d(ffi: Ffi): float;
declare function neg_zero(ffi: Ffi): float;
declare function is_nan(ffi: Ffi, x: float): int;
declare function max_i(ffi: Ffi): int;
declare function min_i(ffi: Ffi): int;
declare function add_one(ffi: Ffi, x: int): int;
declare function buf_get(ffi: Ffi): string;
declare function buf_set(ffi: Ffi, s: string): int;
declare function byte_len(ffi: Ffi, s: string): int;
declare function first_byte(ffi: Ffi, s: string): int;
declare function echo(ffi: Ffi, s: string): string;
declare function sum_f64(ffi: Ffi, p: Float64Array, n: int): float;
declare function sum_u8(ffi: Ffi, p: Uint8Array, n: int): int;
declare function sum_i32(ffi: Ffi, p: Int32Array, n: int): int;
declare function first_f32(ffi: Ffi, p: Float32Array): float;

export function main(cli: Cli, ffi: Ffi): Exit {
  if (cli.args.length > 0) {
    // INT64_MAX: TS would round it, so the program stops
    return { code: 0, stdout: `${max_i(ffi)}\n`, stderr: "" };
  }
  const bad = bad_utf8(ffi);
  const two = bool_two(ffi);
  const junk = bool_zero_junk(ffi);
  const nan = nan_d(ffi);
  const before = buf_get(ffi);
  const n = buf_set(ffi, "second");
  const after = buf_get(ffi);
  const big = "é".repeat(100000);
  const f = Float64Array.from([0.5, 1.25, -3]);
  const u = new Uint8Array([255, 1, 300]);
  const shared = new Int32Array([-1, 2, 2147483647]);
  const other = shared;
  const empty = new Float64Array(0);
  const lines = [
    `bad ${bad} ${bad.length} ${str.charCount(bad)} ${bad === "�A�B�"}`,
    `null [${null_str(ffi)}] ${null_str(ffi).length} empty [${empty_str(ffi)}]`,
    `bool ${two} ${two === true} ${!two} ${junk} ${junk === false} ${from_bool(ffi, true)} ${from_bool(ffi, false)}`,
    `float ${nan} ${Number.isNaN(nan)} ${nan === nan} ${inf_d(ffi)} ${-inf_d(ffi)} ${neg_zero(ffi)} ${1 / neg_zero(ffi)}`,
    `nan in ${is_nan(ffi, Number.NaN)} ${is_nan(ffi, 1.5)}`,
    `int ${min_i(ffi)} ${add_one(ffi, -1)}`,
    `copy ${before} ${n} ${after} ${before}`,
    `args ${byte_len(ffi, "héllo")} ${byte_len(ffi, "a\u0000b")} ${first_byte(ffi, "")} ${byte_len(ffi, big)}`,
    `echo ${echo(ffi, "한글")} ${echo(ffi, big).length}`,
    `typed ${sum_f64(ffi, f, f.length)} ${sum_u8(ffi, u, u.length)} ${sum_i32(ffi, shared, 3)} ${other[0] ?? 0} ${sum_f64(ffi, empty, 0)} ${first_f32(ffi, new Float32Array([0.1]))} ${sum_i32(ffi, shared.slice(1), 2)}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
