# Error codes

One short file per code: `docs/errors/E209.md`, or `marmot explain E209`.

| Code | Meaning |
|---|---|
| MARMOT-E100 | no `any`, `unknown`, `never` or `object` type |
| MARMOT-E101 | a type with both `null` and `undefined`, `null`/`undefined` alone, or `void` other than as a return type |
| MARMOT-E102 | restricted exceptions: `return`, `break` or `continue` leaving a `try` that has `finally`; an arrow function given to a standard function that can throw |
| MARMOT-E103 | no `this` or `new` outside classes (`new` only for the classes of this program) |
| MARMOT-E104 | no `==` or `!=` |
| MARMOT-E106 | value cannot be changed here (changing parameters, loop variables, module values or `class` values, assigning a field two levels down, using a changing method as a value, `xs[f(x)] += …`, `fill`, module-level `let`) |
| MARMOT-E107 | no string indexing `s[i]` (`s.at(i)`, `s.charAt(i)`) |
| MARMOT-E108 | no TS global functions (`JSON`, `Object` ...); `Math` and `Number` only as namespaces |
| MARMOT-E109 | no `async`, `await`, `Promise`, generators or event-loop callbacks (`w.onmessage = …`) |
| MARMOT-E110 | unsupported type syntax or assertion (narrowing `as`, `x!`, computed or mixed `enum` members, `&`, conditional and mapped types ...) |
| MARMOT-E111 | restricted `import` and `export` forms (no `export default`, `export { }` ...) |
| MARMOT-E112 | no `var` |
| MARMOT-E113 | restricted function values (no named function expressions, rest or optional parameters in function types, optional calls `f?.()`, functions in unions, `===` on functions, a function argument of a standard function that is not a variable or field) |
| MARMOT-E114 | other unsupported syntax (destructuring, bit operators, `typeof`, `in`, the comma operator ...) |
| MARMOT-E115 | restricted regular expressions (the only flag is `g`, and only in `replace` / `replaceAll`; only in `test`, `split`, `replace`, `replaceAll`; no named groups in `replace`) |
| MARMOT-E116 | no type parameter constraints or defaults, no generic arrow functions |
| MARMOT-E117 | circular import |
| MARMOT-E118 | imported file or name not found or not exported |
| MARMOT-E119 | class restrictions: `extends` only of `Error` or an error class (which starts its constructor with `super(…)` and has no methods or type parameters); no `abstract`, `static`, `private`/`protected`, `#fields`, `get`/`set`, `override` or class expressions; every field set once at the top level of the constructor (no `this` as a value, no `return`); field initializers cannot see constructor parameters |
| MARMOT-E199 | TS syntax error |
| MARMOT-E200 | unknown name |
| MARMOT-E201 | type mismatch |
| MARMOT-E203 | operator on `decimal` |
| MARMOT-E204 | implicit conversion TS would make differently (string + a record or array, a record as a condition, `\|\|`/`&&` as a non-boolean value) |
| MARMOT-E205 | unknown field, method or standard function |
| MARMOT-E206 | a field of a value that may be missing (`T \| undefined`, `T \| null`, `.value`/`.error` of an `Option` or `Result`) read without checking it |
| MARMOT-E207 | `Result` discarded |
| MARMOT-E208 | `switch` case problem (missing, falling through, duplicate, `default` rules) |
| MARMOT-E209 | `===` on records, arrays or Maps, on a union of records, or between `T \| null` and `T \| undefined` |
| MARMOT-E210 | name cannot be reassigned (`const`, parameters; outer variables inside an arrow function a standard function runs, other than a sort comparison; outer values changed in place inside any arrow function) |
| MARMOT-E211 | type cannot be inferred (write the type) |
| MARMOT-E212 | wrong number of arguments |
| MARMOT-E213 | invalid literal (including a large `int` that TS would round) |
| MARMOT-E214 | duplicate or reserved name |
| MARMOT-E215 | shape of an entry function (`main`, `handle`, test functions) |
| MARMOT-E217 | changed value is also held elsewhere (TS would change both): the initial value is not new, or it is changed after being stored elsewhere |
| MARMOT-E218 | a variable is changed in place after a function value captured it (in TS the function and any other holder would see the change), or in a loop that makes the function value and does not declare the variable; a variable shared with a function value holds a function value |
| MARMOT-E220 | a tensor shape does not fit: the sizes of `Tensor<[R, C]>` types disagree (inner sizes of `tensor.matmul`, two shapes of `tensor.add`, an argument of the wrong shape), or a size only known at run time is passed where a size is fixed |
| MARMOT-E300 | no global I/O (`console`, `process`, `fetch`, `Date` ...) |
| MARMOT-E301 | capability value escapes (stored in a variable, record or array, returned, rebound) |
| MARMOT-E302 | capability types only as function parameter types |
| MARMOT-E303 | C function declaration (`declare function`): first parameter `ffi: Ffi`, then the capabilities the C function uses (its declared effects); values only int, float, boolean and string |
| MARMOT-E304 | effect not allowed by the permissions of its package in `marmot.json` (`marmot fix` adds them) |
| MARMOT-E305 | a name that comes from an official package (`sqlite`, `http-server`, `tensor`) the program does not use: `marmot add` it |
| MARMOT-E400 | warning: a `while` or `do…while` loop not shown to end (no decreasing measure found, or the written `decreases(…)` does not decrease); error: `decreases(…)` in a loop that cannot be read |
| MARMOT-E401 | a worker started inside a call cycle |
| MARMOT-E402 | `for...in`; `for...of` over something that is not an array, Set, Map, string or `m.keys()`/`m.values()`/`m.entries()`; `continue` inside `try … finally` in a `for` loop |
| MARMOT-E403 | the loop variable of `for...of`, or the value `for...of` iterates over, is changed in the body |
| MARMOT-E404 | not all paths `return` |
| MARMOT-E405 | warning: recursive call without a decreasing argument; error: every path calls the function again (it never ends), `decreases(…)` not the first statement of a function or loop body, or unreadable |
| MARMOT-E406 | a recursive type (one that contains itself) holds a function type |
