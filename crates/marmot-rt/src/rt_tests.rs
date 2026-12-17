use super::*;

// ---------- tests (also run under Miri: `cargo +nightly miri test -p marmot-rt`) ----------

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// Check mode for this test's thread only (tests run in parallel).
        pub(crate) static RC_CHECK_HERE: Cell<bool> = const { Cell::new(false) };
    }

    /// Runs `f` and checks that every value it made on this thread was freed.
    fn balanced(check: bool, f: impl FnOnce()) {
        RC_CHECK_HERE.with(|c| c.set(check));
        let before = here_live();
        f();
        assert_eq!(here_live(), before, "values left alive");
    }

    /// Both ways: as shipped (freed memory goes back) and in check mode (poisoned).
    fn both(f: impl Fn()) {
        balanced(false, &f);
        balanced(true, &f);
    }

    fn str_v(x: &str) -> V {
        new_str(x.to_string())
    }

    fn text(v: V) -> String {
        s(v).to_string()
    }

    /// A type description the runtime caches by address (so it must stay put).
    fn desc(d: &'static str) -> (V, i64) {
        (d.as_ptr() as V, d.len() as i64)
    }

    /// Compiled code reads arrays and reference counts directly (`native/func/arrays.rs`):
    /// `ArrObj` words 2–4 are the elements' pointer, length and capacity, and the `Rc` strong
    /// count is the word two before a value.
    #[test]
    fn rc_layout_matches_the_compiler() {
        both(|| {
            let a = marmot_arr_new(0);
            let a = marmot_arr_push(a, 7);
            let a = marmot_arr_push(a, 9);
            let w = a as *const i64;
            // SAFETY: `a` is a live array; the words read are inside its `RcInner`.
            unsafe {
                let ptr = *w.add(2) as *const i64;
                assert_eq!((*ptr, *ptr.add(1)), (7, 9));
                assert_eq!(*w.add(3), 2);
                assert!(*w.add(4) >= 2);
                assert_eq!(*w.sub(2), 1);
                marmot_dup(a);
                assert_eq!(*w.sub(2), 2);
            }
            assert_eq!(marmot_arr_len(a), 2);
            marmot_drop(a);
            marmot_drop(a);
        });
    }

    /// A fill of booleans keeps them one byte each (the compiled sieve reads that form).
    #[test]
    fn push_n_keeps_booleans_packed() {
        both(|| {
            let a = marmot_arr_new(PACKED);
            let a = marmot_arr_push(a, 1);
            let a = marmot_arr_push_n(a, 1, 5);
            let a = marmot_arr_push_n(a, 0, 2);
            // SAFETY: `a` is a live array.
            let o = unsafe { &*(a as *const ArrObj) };
            assert_eq!(o.heap, PACKED);
            assert_eq!(o.v.bytes(), &[1, 1, 1, 1, 1, 1, 0, 0]);
            marmot_drop(a);
        });
    }

    #[test]
    fn none_is_shared_and_never_unique() {
        both(|| {
            let (a, b) = (none(), none());
            assert_eq!(a, b);
            assert_eq!(marmot_unique(a), 0);
            marmot_drop(a);
            marmot_drop(b);
        });
    }

    /// `indexOf`, `lastIndexOf`, `includes`, `startsWith` and `endsWith` with a position agree with
    /// a plain UTF-16 reference on text with 1-, 2-, 3- and 4-byte characters, for every position
    /// (also inside a surrogate pair), long enough to cross several checkpoints.
    #[test]
    fn string_positions_match_the_utf16_reference() {
        for reps in [3usize, 40] {
            let unit = "ab가나😀é-";
            let text: String = unit.repeat(reps);
            let u: Vec<u16> = text.encode_utf16().collect();
            let a = str_v(&text);
            for needle in ["가", "😀é", "b가", "-", "zz", "", "é-ab"] {
                let (n, nu) = (str_v(needle), needle.encode_utf16().collect::<Vec<u16>>());
                for from in -2..(u.len() as i64 + 3) {
                    let f = from.max(0) as usize;
                    let first =
                        (f..=u.len()).find(|&i| u[i.min(u.len())..].starts_with(&nu) && i + nu.len() <= u.len());
                    let want_first = first.map_or(-1, |i| i as i64);
                    let want_first = if nu.is_empty() { from.clamp(0, u.len() as i64) } else { want_first };
                    assert_eq!(marmot_str_index_of(a, n, from), want_first, "indexOf {needle:?} from {from}");
                    assert_eq!(
                        marmot_str_includes(a, n, from),
                        i64::from(want_first >= 0 || nu.is_empty()),
                        "includes"
                    );
                    let last = (0..=f.min(u.len())).rev().find(|&i| i + nu.len() <= u.len() && u[i..].starts_with(&nu));
                    let want_last =
                        if nu.is_empty() { from.clamp(0, u.len() as i64) } else { last.map_or(-1, |i| i as i64) };
                    assert_eq!(marmot_str_last_index_of(a, n, from), want_last, "lastIndexOf {needle:?} from {from}");
                    let at = f.min(u.len());
                    assert_eq!(
                        marmot_str_starts(a, n, from),
                        i64::from(u[at..].starts_with(&nu)),
                        "startsWith {needle:?} {from}"
                    );
                    let end = f.min(u.len());
                    assert_eq!(
                        marmot_str_ends(a, n, from),
                        i64::from(u[..end].ends_with(&nu)),
                        "endsWith {needle:?} {from}"
                    );
                }
                marmot_drop(n);
            }
            marmot_drop(a);
        }
        // ASCII text needs no table (short, then long)
        let ascii = str_v(&"xyz-".repeat(80));
        let z = str_v("-");
        assert_eq!(marmot_str_index_of(ascii, z, 5), 7);
        assert_eq!(marmot_str_last_index_of(ascii, z, 300), 299);
        assert_eq!(marmot_str_last_index_of(ascii, z, 4000), 319);
        marmot_drop(z);
        marmot_drop(ascii);
    }

    /// `length`, `slice` and `substring` of short and long text, with and without an index built
    /// first, agree with a UTF-16 reference (a cut inside a surrogate pair stops the program, so those
    /// cuts are left out here; `tests/native/loneSurrogate` runs them).
    #[test]
    fn string_length_and_slices_match_the_utf16_reference() {
        for src in ["", "abc", "가나다", "a😀b", &"ab가😀é".repeat(3), &"ab가😀é".repeat(60)] {
            let u: Vec<u16> = src.encode_utf16().collect();
            for indexed in [false, true] {
                let a = str_v(src);
                if indexed {
                    let c = marmot_str_char_at(a, 0);
                    marmot_drop(c);
                }
                assert_eq!(marmot_str_utf16_len(a), u.len() as i64, "length of {src:?}");
                let n = u.len() as i64;
                for start in (-n - 2..n + 2).step_by(3) {
                    for end in (-n - 2..n + 2).step_by(5) {
                        let rel = |i: i64| (if i < 0 { (n + i).max(0) } else { i.min(n) }) as usize;
                        let (f, t) = (rel(start), rel(end));
                        if let Ok(want) = String::from_utf16(&u[f..t.max(f)]) {
                            let r = marmot_str_slice16(a, start, end);
                            assert_eq!(text(r), want, "{src:?}.slice({start}, {end}) indexed {indexed}");
                            marmot_drop(r);
                        }
                        let clamp = |i: i64| i.clamp(0, n) as usize;
                        let (p, q) = (clamp(start), clamp(end));
                        if let Ok(want) = String::from_utf16(&u[p.min(q)..p.max(q)]) {
                            let r = marmot_str_substring(a, start, end);
                            assert_eq!(text(r), want, "{src:?}.substring({start}, {end}) indexed {indexed}");
                            marmot_drop(r);
                        }
                    }
                }
                marmot_drop(a);
            }
        }
    }

    #[test]
    fn strings_dup_and_drop() {
        both(|| {
            let a = str_v("héllo");
            marmot_dup(a);
            assert_eq!(strong(a), 2);
            marmot_drop(a);
            let b = marmot_str_concat(a, a);
            assert_eq!(text(b), "héllohéllo");
            marmot_drop(a);
            marmot_drop(b);
        });
    }

    #[test]
    fn literals_are_never_freed() {
        both(|| {
            let l = lit("kind");
            for _ in 0..3 {
                marmot_dup(l);
                marmot_drop(l);
                marmot_drop(l);
            }
            assert_eq!(text(l), "kind");
        });
    }

    #[test]
    fn array_push_updates_in_place_or_copies() {
        both(|| {
            let a = marmot_arr_new(1);
            let a = marmot_arr_push(a, str_v("x"));
            marmot_dup(a); // a second holder: the next push must copy
            let b = marmot_arr_push(a, str_v("y"));
            assert_ne!(a, b);
            assert_eq!((marmot_arr_len(a), marmot_arr_len(b)), (1, 2));
            // the copy holds its own reference to the shared element
            assert_eq!(strong(marmot_arr_get(a, 0)), 2);
            let c = marmot_arr_push(b, str_v("z"));
            assert_eq!(b, c, "the only holder updates in place");
            marmot_drop(a);
            assert_eq!(text(marmot_arr_get(c, 0)), "x");
            marmot_drop(c);
        });
    }

    #[test]
    fn array_set_drops_what_it_replaces() {
        both(|| {
            let a = marmot_arr_push(marmot_arr_new(1), str_v("old"));
            let r = marmot_arr_set(a, 0, str_v("new"));
            let a2 = field(r, 1);
            assert_eq!(text(marmot_arr_get(a2, 0)), "new");
            marmot_drop(r);
            // out of range: both arguments are consumed, the answer is none
            let b = marmot_arr_push(marmot_arr_new(1), str_v("b"));
            let r = marmot_arr_set(b, 5, str_v("lost"));
            assert_eq!(text(field(r, 0)), "none");
            marmot_drop(r);
        });
    }

    #[test]
    fn array_slices_extend_and_splice() {
        both(|| {
            let mut a = marmot_arr_new(1);
            for x in ["a", "b", "c", "d"] {
                a = marmot_arr_push(a, str_v(x));
            }
            let sl = marmot_arr_slice(a, 1, -1);
            let rev = marmot_arr_reversed(a);
            let z = str_v("z");
            let with = marmot_arr_with(a, 0, z); // borrows `z`
            let empty = marmot_arr_new(1);
            let sp = marmot_arr_spliced(a, 1, 2, empty);
            marmot_drop(empty);
            marmot_dup(sl);
            let ext = marmot_arr_extend(sl, rev);
            assert_eq!(marmot_arr_len(ext), 6);
            let sep = str_v(",");
            let j = marmot_arr_join(ext, sep);
            assert_eq!(text(j), "b,c,d,c,b,a");
            assert_eq!(text(marmot_arr_get(with, 0)), "z");
            assert_eq!(marmot_arr_len(sp), 2);
            for v in [a, sl, rev, z, with, sp, ext, sep, j] {
                marmot_drop(v);
            }
        });
    }

    #[test]
    fn maps_overwrite_and_copy_on_write() {
        both(|| {
            let m = marmot_map_new(1, 1);
            let m = marmot_map_set(m, str_v("k"), str_v("v1"));
            let m = marmot_map_set(m, str_v("k"), str_v("v2")); // drops the new key and "v1"
            assert_eq!(marmot_map_len(m), 1);
            marmot_dup(m);
            let n = marmot_map_set(m, str_v("j"), str_v("w"));
            assert_ne!(m, n);
            assert_eq!((marmot_map_len(m), marmot_map_len(n)), (1, 2));
            let k = str_v("k");
            let got = marmot_map_get(n, k);
            assert_eq!(text(field(got, 1)), "v2");
            let keys = marmot_map_keys(n);
            let vals = marmot_map_values(n);
            assert_eq!(marmot_arr_len(keys) + marmot_arr_len(vals), 4);
            for v in [m, n, k, got, keys, vals] {
                marmot_drop(v);
            }
            // int keys, int values: nothing to free inside
            let m = marmot_map_set(marmot_map_new(0, 0), 7, 70);
            let m = marmot_map_set(m, 7, 71);
            assert_eq!(marmot_map_has(m, 7), 1);
            marmot_drop(m);
        });
    }

    #[test]
    fn records_free_their_heap_fields() {
        both(|| {
            let child = str_v("inner");
            let arr = marmot_arr_push(marmot_arr_new(1), child);
            // { a: int, b: string[], c: string }: fields 1 and 2 are heap values
            let r = marmot_alloc(3, 0b110, shape(&["a", "b", "c"]));
            set_field(r, 0, 42);
            set_field(r, 1, arr);
            set_field(r, 2, str_v("c"));
            marmot_dup(r);
            assert_eq!(marmot_unique(r), 0);
            marmot_drop(r);
            assert_eq!(marmot_unique(r), 1);
            let o = some(r, true);
            marmot_drop(o);
        });
    }

    #[test]
    fn decimals() {
        both(|| {
            let a = marmot_dec_parse(str_v_static("1.25"));
            let b = marmot_dec_from_int(3);
            let c = marmot_dec_mul(field(a, 1), b);
            let t = marmot_dec_to_string(c);
            assert_eq!(text(t), "3.75");
            for v in [a, b, c, t] {
                marmot_drop(v);
            }
        });
    }

    /// A string the test keeps for the whole run (immortal, like a literal).
    fn str_v_static(x: &'static str) -> V {
        lit(x)
    }

    /// A nested value of type `{ m: Map<string, string[]>, n: int, s: string }`.
    const NESTED: &str = "r3:1:mmsas1:ni1:ss";

    fn nested() -> V {
        let list = marmot_arr_push(marmot_arr_push(marmot_arr_new(1), str_v("a")), str_v("b"));
        let m = marmot_map_set(marmot_map_new(1, 1), str_v("key"), list);
        let r = marmot_alloc(3, 0b101, shape(&["m", "n", "s"]));
        set_field(r, 0, m);
        set_field(r, 1, -5);
        set_field(r, 2, str_v("✓ text"));
        r
    }

    #[test]
    fn worker_copies_are_deep_and_freed() {
        both(|| {
            let (ptr, len) = desc(NESTED);
            let v = nested();
            // the sender still holds `v`: the message is a deep copy
            marmot_dup(v);
            let copy = export_message(v, true).take();
            assert_eq!(marmot_equals(v, copy, ptr, len), 1);
            // nothing is shared between the two
            assert_eq!(strong(field(v, 0)), 1);
            assert_eq!(strong(field(copy, 0)), 1);
            assert_ne!(field(v, 0), field(copy, 0));
            marmot_drop(v);
            let j = marmot_json_encode(copy, ptr, len);
            let t = marmot_json_stringify(j);
            assert_eq!(text(t), r#"{"m":{"key":["a","b"]},"n":-5,"s":"✓ text"}"#);
            marmot_drop(copy);
            marmot_drop(j);
            let back = marmot_json_decode(t, ptr, len);
            assert_eq!(text(field(back, 0)), "ok");
            marmot_drop(t);
            marmot_drop(back);
        });
    }

    #[test]
    fn a_message_held_alone_moves_without_a_copy() {
        both(|| {
            let v = nested();
            let m = field(v, 0);
            // the last reference goes with the message: the same objects arrive
            let got = export_message(v, true).take();
            assert_eq!(got, v);
            assert_eq!(field(got, 0), m);
            marmot_drop(got);
        });
    }

    #[test]
    fn transfer_moves_the_elements_and_detaches() {
        both(|| {
            let t = marmot_ta_new(8, 4);
            let p = ta(t).ptr_addr();
            // `w.postMessage(t, [t.buffer])`: the variable and the message hold `t`
            marmot_dup(t);
            marmot_transfer_mark(t, 1);
            let got = export_message(t, true).take();
            assert!(ta(t).detached());
            assert_eq!(ta(t).len, 0);
            assert_eq!(ta(got).len, 4);
            assert_eq!(ta(got).ptr_addr(), p);
            let t = marmot_ta_detach(t);
            assert!(ta(t).detached());
            marmot_drop(t);
            marmot_drop(got);
            // another holder: the elements are copied and only the variable is detached
            let t = marmot_ta_new(8, 4);
            marmot_dup(t); // another name holds it
            marmot_dup(t); // the message
            marmot_transfer_mark(t, 1);
            let got = export_message(t, true).take();
            assert!(!ta(t).detached());
            assert_eq!(ta(got).len, 4);
            let v = marmot_ta_detach(t);
            assert!(ta(v).detached());
            assert_eq!(ta(t).len, 4);
            marmot_drop(v);
            marmot_drop(t);
            marmot_drop(got);
        });
    }

    #[test]
    fn a_value_equals_itself() {
        // `equals(x, x)`: both sides are the same object (two views of it at once)
        both(|| {
            let (ptr, len) = desc(NESTED);
            let v = nested();
            assert_eq!(marmot_equals(v, v, ptr, len), 1);
            let m = field(v, 0);
            let (mp, ml) = desc("msas");
            assert_eq!(marmot_equals(m, m, mp, ml), 1);
            let xs = marmot_arr_push(marmot_arr_new(1), str_v("a"));
            let (ap, al) = desc("as");
            assert_eq!(marmot_equals(xs, xs, ap, al), 1);
            // `[...xs, ...xs]` when `xs` is the only reference: extended with itself
            marmot_dup(xs);
            let ys = marmot_arr_extend(xs, xs);
            assert_eq!(marmot_arr_len(ys), 2);
            marmot_drop(xs);
            let one = marmot_arr_push(marmot_arr_new(1), str_v("b"));
            let two = marmot_arr_extend(one, one);
            let j = marmot_arr_join(two, lit(","));
            assert_eq!(text(j), "b,b");
            for x in [v, ys, two, j] {
                marmot_drop(x);
            }
        });
    }

    /// The one-pass decoder accepts what the tree path accepts and builds the same value.
    #[test]
    fn one_pass_decode_agrees_with_the_tree_path() {
        const T: &str = "r5:1:ai1:bf1:cs1:dar1:1:xi1:ens";
        both(|| {
            let (ptr, len) = desc(T);
            let ds = descs(ptr, len);
            for (lenient, doc) in [
                (true, r#"{"a":1,"b":2.5,"c":"x","d":[{"x":1},{"x":-2}],"e":"y"}"#),
                (true, r#"{"e":null,"d":[],"c":"é\n\u00e9","b":1e3,"a":3.0}"#),
                (true, r#"{"a":1,"b":2,"c":"x","d":[]}"#),
                (true, r#"{"a":1,"a":2,"b":2,"c":"x","d":[],"zzz":[1,{"q":null}]}"#),
                (true, r#"{"a":9007199254740993,"b":2,"c":"x","d":[]}"#),
                (true, r#"{"a":1.5,"b":2,"c":"x","d":[]}"#),
                (true, r#"{"a":1,"b":"2","c":"x","d":[]}"#),
                (true, r#"{"a":1,"b":2,"c":"x","d":[{"x":true}]}"#),
                (true, r#"{"a":1,"b":2,"d":[]}"#),
                (true, r#"{"a":1,"b":2,"c":"x","d":[]} x"#),
                (true, r#"[1]"#),
                (true, "not json"),
                (false, r#"{"a":1,"b":2,"c":"x","d":[],"e":null}"#),
                (false, r#"{"a":1,"b":2,"c":"x","d":[],"e":null,"extra":1}"#),
                (false, r#"{"a":1,"b":2,"c":"x","d":[]}"#),
            ] {
                let slow = serde_json::from_str::<serde_json::Value>(doc)
                    .ok()
                    .and_then(|v| decode_at(&v, &ds.main, &ds, lenient, &mut "$".to_string()).ok());
                let fast = decode_fast(doc, &ds.main, &ds, lenient);
                match (slow, fast) {
                    (Some(a), Some(b)) => {
                        assert!(eq(a, b, &ds.main, &ds), "{doc}");
                        marmot_drop(a);
                        marmot_drop(b);
                    }
                    (None, None) => {}
                    (a, b) => panic!("{doc}: tree path {a:?}, one pass {b:?}"),
                }
            }
        });
    }

    /// The direct writers print what the `Json` tree path and serde_json print.
    #[test]
    fn direct_json_text_matches_the_tree_path() {
        for x in ["", "plain", "q\"uote\\", "tab\t nl\n cr\r bs\u{8} ff\u{c} \u{1} \u{1f}", "é ✓ 😀 \u{7f} \u{2028}"]
        {
            let mut out = String::new();
            quote_json(x, &mut out);
            assert_eq!(out, serde_json::Value::from(x).to_string());
        }
        for x in [0.0, -0.0, 1.0, -2.5, 1e21, 1e-7, 123456.789, f64::NAN, f64::INFINITY, 5e-324] {
            let mut out = String::new();
            push_float(x, &mut out);
            assert_eq!(out, if x.is_finite() { js_num(x) } else { "null".into() });
        }
        both(|| {
            let (ptr, len) = desc(NESTED);
            let v = nested();
            let ds = descs(ptr, len);
            let mut direct = String::new();
            write_json(v, &ds.main, &ds, &mut direct);
            let j = marmot_json_encode(v, ptr, len);
            let mut tree = String::new();
            stringify(j, &mut tree);
            assert_eq!(direct, tree);
            marmot_drop(j);
            marmot_drop(v);
        });
    }

    #[test]
    fn json_decode_errors_free_what_was_built() {
        both(|| {
            let (ptr, len) = desc(NESTED);
            for bad in [
                r#"{"m":{"key":["a",1]},"n":1,"s":"x"}"#,
                r#"{"m":{"key":["a"]},"n":1.5,"s":"x"}"#,
                r#"{"m":{"key":["a"]},"n":1}"#,
                r#"{"m":{"k1":["a"],"k2":"no"},"n":1,"s":"x"}"#,
                "not json",
            ] {
                let t = str_v(bad);
                let r = marmot_json_decode(t, ptr, len);
                assert_eq!(text(field(r, 1)), "err", "{bad}");
                marmot_drop(t);
                marmot_drop(r);
            }
        });
    }

    // Check mode itself: each misuse must stop the program (exit code 102). Stopping ends the
    // process, so each case runs in a child process: this test program again, given the name.

    fn stops(name: &str, f: impl FnOnce()) {
        if std::env::var("MARMOT_RT_CHILD").as_deref() == Ok(name) {
            RC_CHECK_HERE.with(|c| c.set(true));
            f();
            std::process::exit(0);
        }
        let exe = std::env::current_exe().expect("test program");
        let out = std::process::Command::new(exe)
            .args([name, "--exact", "--test-threads=1", "--nocapture"])
            .env("MARMOT_RT_CHILD", name)
            .output()
            .expect("runs");
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(102), "{err}");
        assert!(err.contains("marmot: memory error: a value was used after it was freed"), "{err}");
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_double_free() {
        stops("rt_tests::tests::check_mode_catches_a_double_free", || {
            let a = str_v("x");
            marmot_drop(a);
            marmot_drop(a);
        });
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_dup_after_free() {
        stops("rt_tests::tests::check_mode_catches_a_dup_after_free", || {
            let a = marmot_arr_new(0);
            marmot_drop(a);
            marmot_dup(a);
        });
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_read_after_free() {
        stops("rt_tests::tests::check_mode_catches_a_read_after_free", || {
            let m = marmot_map_new(1, 0);
            marmot_drop(m);
            marmot_map_len(m);
        });
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_freed_field() {
        stops("rt_tests::tests::check_mode_catches_a_freed_field", || {
            // a record freed while someone still reads a heap field through it
            let r = marmot_alloc(1, 1, shape(&["s"]));
            set_field(r, 0, str_v("x"));
            let stale = r;
            marmot_drop(r);
            marmot_str_len(field(stale, 0));
        });
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_child_freed_twice() {
        stops("rt_tests::tests::check_mode_catches_a_child_freed_twice", || {
            // the record dropped its field, then the field is dropped again
            let x = str_v("x");
            let r = marmot_alloc(1, 1, shape(&["s"]));
            set_field(r, 0, x);
            marmot_drop(r);
            marmot_drop(x);
        });
    }
}

#[test]
fn heap_keys_order_like_total_cmp() {
    let keys = [f64::NEG_INFINITY, -1e300, -2.5, -0.0, 0.0, 1e-300, 0.5, 3.0, f64::INFINITY, f64::NAN];
    for a in keys {
        for b in keys {
            assert_eq!(colls::total_key_for_test(a).cmp(&colls::total_key_for_test(b)), a.total_cmp(&b), "{a} {b}");
        }
        assert_eq!(colls::key_back_for_test(colls::total_key_for_test(a)).to_bits(), a.to_bits());
    }
}
