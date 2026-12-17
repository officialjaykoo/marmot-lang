# Reading run-time errors

A program that passes `marmot check` can still stop while it runs (int overflow, division by zero, an exception nothing catches, recursion too deep). The message is written for fixing the program from the text alone: **what failed, with the values involved, then the call chain.** Read the first line for the cause, the first `at` line for where, and the lines below it for who called.

```
marmot: division by zero: intDiv(100, 0)
    at Account.split (src/account.marmot.ts:9:12)
    at main (src/main.marmot.ts:51:9)
```

- **First line.** `marmot: <reason>` ends a stop (exit code 101: not an exception, cannot be caught). `marmot: uncaught exception: Name: message` is a `throw` nothing caught (exit code 1, as Node). The reason names the operation and the operands: `int overflow: 4611686018427387904 + 4611686018427387904 does not fit in a 64-bit int`, `remainder by zero: 7 % 0`, `RangeError: Invalid index : 3 (with() on an array of length 3)`, `decimal out of range: 218.28 * 1.05 needs more than 38 digits (round with dec.round(d, places) first)`.
- **`at` lines.** `at <function> (<file>:<line>:<column>)`, innermost call first, as Node prints `Error.stack`. `file` is the module path as the compiler names it; `line` and `column` (1-based, column counted in characters) point at the **call or operation that was executing** in that function: in the first line, the operation that failed; in the others, the call to the frame above. A method is `Class.method`; an arrow function is `outer.<anonymous>`, named after the function it is written in. Standard-library helpers (the tensor checks) and the built-in `Error` constructor are not shown.
- **Ten frames.** At most 10 `at` lines are shown, then `    ...`: the innermost frames are the ones that show the cause (V8 limits `Error.stackTraceLimit` to 10 the same way). A stack overflow (Windows; elsewhere the operating system stops the program without a message) shows the innermost 10: the repeating function is the recursion that never ends or goes too deep.
- **Exceptions.** The trace is taken where the exception is thrown (`throw` or a runtime-raised error), not where it was constructed or caught. A value that is rethrown shows the place of the rethrow.
- **Lone surrogates.** `marmot: s.charAt(1) would give a lone UTF-16 surrogate (U+D83D, the first half of a character past U+FFFF, at position 1); …`: `charAt`, `at`, `slice`, `substring`, `padStart`/`padEnd`, `split("")`, `replaceAll("", t)` and regular expression `split`/`replace` stop where TS would make a string with half of a character (a marmot string is UTF-8). Work by whole characters (`str.chars(s)`) or by number (`s.codePointAt(i)`). `json.fromStr` and `json.decode` give an `err` (`invalid JSON: the escape \uD800 at byte 3 is a lone UTF-16 surrogate …`).
- **JSON decoding.** `json.decode<T>(text)` does not stop: it returns an `err` whose text names the path, what was expected and what was found (`$.items[2].id: expected an integer, got a string`).
- **Servers and workers.** A crash inside `handle` or a worker prints the same lines on stderr and ends only that request (HTTP 500) or worker (the parent's `w.receive()` gives an `ErrorEvent` whose `message` is the reason, or `Uncaught Error: …` for an exception; `docs/rules/11-workers.md`).
- **`marmot test`.** A test that stops shows `crashed: <reason>` and the `at` lines under its name; a test that throws shows `file:line:col  uncaught exception: …` at the throw.

Fixing from the message: an overflow or `not exact as a TS number` names the operands, so look for the loop or accumulator that grew them (use `number` where TS rounding is acceptable, or `decimal`); a division or remainder by zero names the zero divisor, so guard it where the first `at` line points; an out-of-range index names both the index and the length.

Cost: nothing runs at a normal call. The runtime finds the frames only when a stop or a `throw` happens, by scanning the stack for return addresses into compiled functions and looking each one up in a table the compiler writes into every program (one entry per function: address, name, and the source position of each call). Programs are a little larger (about 10 KB in a 6 MB program); speed is unchanged (`tests/perf/README.md`, *Batch 6*).
