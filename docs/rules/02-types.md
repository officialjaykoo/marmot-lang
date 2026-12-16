# Types

`number` (TS's number, a double; the same as `float`) · `int` (an integer: integer literals, `.length`, indexes, `intDiv`, `Math.floor` …; stored in 64 bits but only values a TS number holds exactly — every integer up to 2^53, above that only doubles such as `2 ** 60`; a result TS would round stops the program, and above 2^53 it prints as TS does (`1152921504606847000`)) · `decimal` (exact decimal) · `boolean` · `string` · string literal `"A"` · `T[]` · tuple `[A, B]` · `Map<K, V>` (K is string or int) · record `{ a: T; b?: U }` and `interface` · union `A | B` · `T | undefined` (= `Option<T>`) · `T | null` · `enum` · `Result<T, E>` · `Json` · capabilities `Fs`, `Db`, `Net`, `Rand`, `Clock`, `Log`, `Ffi` · `Table<T>` · workers: `Worker<In, Out>`, `MessageEvent<T>`, `ErrorEvent`, `DedicatedWorkerGlobalScope<T>` (`docs/rules/11-workers.md`).

- **Numbers as in TS:** an `int` is a TS number that is an integer; where they meet (`n / 2`, `n * 1.5`, `[1, 2.5]`, `c ? 1 : 0.5`, an `int` passed for a `number`) the `int` is the same double, and the result is a `number`. `1 / 2` is `0.5`. A `let` that later holds a fraction is a `number` from the start (`let s = 0; s += x;` with `x: number`). A `number` where an integer is needed is converted as TS does: method positions (`s.slice(1.7)` is `slice(1)`), `xs[1.5]` (undefined), `for (let i = 0; i < 2.5; i++)`; a `number` stored where an `int` is declared is an error (E201: declare `number`, or round with `Math.trunc`).
- **Missing values:** `T | undefined` (written `Option<T>` too: what `m.get(k)`, `xs.find(…)`, `xs[i]`, `xs.at(i)`, `a?: T` give) and `T | null` are different types, as in TS (`null` is not `undefined`); a type holds one of them, not both (E101). A present value goes where one may be missing without `some(…)`. After `x !== undefined`, `x !== null`, `x != null`, `if (x)`, an early `return`, or `x = value` on a `let`, `x` is the value (paths too: `p.a !== undefined && p.a.length > 0`). `a ?? b`, `a?.b`, `a?.m()`, `a?.[i]`, `x ??= v` work as in TS (`b` is evaluated only when needed). An optional property `a?: T` may be left out of a record literal; an optional parameter `x?: T` or one with a default `x: T = v` may be left out of a call. `null` or `undefined` needs a declared type (`let best: Item | null = null;`). Reading a field of a value that may be missing is E206 (fix: `?.`). `o.kind === "some"` and `o.value` still work.
- `Result<T, E> = { kind: "ok"; value: T } | { kind: "err"; error: E }`.
- **`interface`** is a record type; `interface B extends A` adds A's fields. A record with more fields may be passed where fewer are expected (TS structural typing; the value is copied, which is the same since values are never shared). **`enum`**: all members strings (`enum Dir { Up = "UP" }`: `Dir` is the union `"UP" | …`, `switch` takes `case Dir.Up:`) or all integers (`enum Level { Low, High = 10 }`: `Level` is `int`); `E.A` (and `E["A"]`) is the member's value; on an integer enum `Level[n]` is the member's name as `string | undefined` (TS's reverse mapping; the last member with that value; `n` is a name or a number literal); a string enum has no reverse mapping (E205); computed members do not exist. **Tuples** `[A, B]`: `t[0]` (a literal index) is an `A`; an array literal is a tuple where one is expected. **`x as T`** only widens (a value already of that type, `as const` changes nothing); narrowing `as` and `x!` are E110. `satisfies T` checks.
- `Json = { kind: "null" } | { kind: "bool"; value: boolean } | { kind: "number"; value: float } | { kind: "string"; value: string } | { kind: "array"; items: Json[] } | { kind: "object"; fields: Map<string, Json> }`.
- String literals and their unions (`type Mode = "on" | "off"`) are `string`: string methods and `.length` work on them.
- Discriminated unions are split by a string literal field such as `kind`. Inside `if (x.kind === "some")` and `switch (x.kind)`, `x` is narrowed to that case. Field paths narrow too: `if (r.value.kind === "string") r.value.value`, `w.box.mode === "on"` (when the root is a `const`, a parameter or a loop variable; values do not change, so this is the same as TS path narrowing).
- An empty value whose type cannot be inferred (`[]`, `none()`, `map.empty()`) gets a type on the variable or a type argument: `const xs: string[] = [];`, `map.empty<string, int>()`.
- Generics: top-level `type Box<T> = { value: T }`, `function first<T>(xs: T[]): Option<T>`. Type parameters have no constraints (`extends`) or defaults, and inside the function `T` is opaque (pass it, store it, `equals`). At a call the type is inferred or given: `first<int>(xs)`. `json.encode`, `json.decode` and `table` do not take types that contain `T`.

### 2.1 class (no inheritance)

```ts
class Counter implements Sized {          // implements: the fields must equal that record type exactly
  readonly label: string = "n";           // fields have types and are all read-only
  constructor(readonly count: int) {}     // readonly and public parameters are fields
  inc(): Counter { return new Counter(this.count + 1); }   // a changed value is a new instance
}
```

- The fields become the record type `Counter`; methods are plain functions taking `this` as the first argument (the callee is known at compile time, so effect and recursion checks work as usual). Generic classes (`class Stack<T>`) and generic methods work too.
- Values of a class type are made only with `new`: a record literal or a record of the same shape cannot go where the class type is expected (in TS that object has no methods). `json.decode<Counter>` is not allowed either. The other way round, a class value can go where a record type with exactly the same fields is expected (`json.encode` sees only the fields).
- Constructor order: field initializers → `readonly` parameters → body. `this.field = value;` at the top level of the body sets a field once; after that, read it as `this.field`. Every field must be set.
- `this.field = …` inside a method is E106. Instead of inheritance, hold another class as a field (composition) or use a discriminated union of classes (`type Mark = Dot | Line`, with a `kind` field) — methods can still be called after narrowing.
- The only inheritance is from `Error` (section 2.3).

### 2.2 Function values (closures)

```ts
type Op = (a: number, b: number) => number;          // a function type
function makeAdder(n: number): (x: number) => number {
  return (x: number): number => x + n;               // captures n
}
function total(xs: number[], k: number): number {
  function scaled(x: number): number { return x * k; } // a nested function may capture too
  const twice = (f: (x: number) => number, x: number): number => f(f(x));
  return xs.map(scaled).reduce((a, b) => a + b, 0) + twice(makeAdder(k), 0);
}
```

- Arrow functions, `function (…) { … }` expressions and functions declared inside a function are values: stored in `const`, record fields and arrays, passed and returned, called as `f(x)`, `o.f(x)` or `make()(x)` (an array element is `T | undefined`: check it first). Function types are `(x: A, y: B) => R`.
- A function value sees the variables around it, as in TS. A captured `let` that is rebound inside a function value or after the capture (`let count = 0; const inc = () => count++;`) is shared by the function value and the code around it, as in TS: each sees the other's rebinding (`=`, `+=`, `++`, `??=` …). Such a variable is not narrowed (`x !== undefined` does not make it present), because a call may change it at any time. A captured variable that is changed in place after the capture (`xs.push(x)`, `p.f = v`, `m.set(k, v)`), or a shared variable holding a function value, is E218: rebind it instead (`xs = [...xs, x]`). A function value may capture a capability (`(msg: string) => log.info(msg)`); the checker follows its effects wherever it is called (see [5. Capabilities](05-capabilities.md), *Effects and permissions*).
- `void` is a return type (also in function types `(x: T) => void`): such a function may end without `return` or with `return;`, and its value is `undefined`. A block-bodied arrow function that returns no value is `void`; one given where `void` is expected may end with any expression (TS ignores its value).
- `x++`, `++x` and `x += v` give a value (as in TS) as a `return` value, a variable's initial value and an arrow function's body (`() => count++`); elsewhere in an expression they are E106.
- An arrow function used as a value needs parameter types unless the place it goes to has a function type (E211). Its parameters have exactly the types of that function type (E201); `(x) => …` where `(x, i) => …` is expected is fine (TS passes the rest). `xs.map(f)` with a named function or a variable works like `xs.map((x, i) => f(x))`; any other expression there is E113 (store it in a `const` first).
- A recursive `const f = (n: number): number => … f(n - 1) …` needs full types and must end like a function (E405). A nested `function` that uses the variables around it is placed where it is written: call it after its declaration.
- Not supported: function values in unions (`(() => T) | undefined`, E113), `===` on functions (E209), function values in JSON, templates, `equals`, worker messages and database rows, generic function values (E116), named function expressions, optional or rest parameters in function types (E113), and recursive types holding a function that takes or returns them (`type R = { f: (r: R) => number }`, E406: a function applied to itself could run forever unseen).

### 2.3 Exceptions

```ts
class NotFound extends Error {
  key: string;
  constructor(key: string) {
    super(`missing ${key}`);      // first
    this.name = "NotFound";       // a field of Error may be set
    this.key = key;
  }
}
try {
  load(k);
} catch (e) {                     // e: Error
  if (e instanceof NotFound) { log(e.key); } else { throw e; }
} finally {
  done();
}
```

- `throw`, `try`/`catch`/`finally`, `new Error(message?)` (fields `message` and `name`), `class X extends Error` and `extends` of such a class, and `e instanceof X` behave as in TS. Only errors are thrown (E201: `throw "text"` is refused), so the `catch` variable is always an `Error`; it has no type annotation (E110). `instanceof` takes an error class and an error value (E114); in an `if` it narrows like a `kind` check.
- An error class: constructor starting with `super(…)` (or no constructor: the parent's parameters), its own typed fields, no methods and no type parameters (E119). It is a class value (E106 applies). Without `this.name = …` its `name` is `"Error"`, as in TS.
- `return`, `break` and `continue` cannot leave a `try` that has `finally` (E102: set a variable and act after the statement).
- An arrow function given to a standard function (`map`, `filter`, `??`, `?.` …) runs inside it and cannot throw (E102): write the loop or condition as statements.
- An exception nothing catches ends the program with code 1 (as Node) and `marmot: uncaught exception: Name: message` plus the call chain at the `throw` (`    at function (file:line:col)`) on stderr; in `handle` the request gets 500 and changes nothing in the database. A stop (`marmot: …`, code 101: division by zero, overflow, a stack overflow) is not an exception and cannot be caught.
- `Result<T, E>` stays the way for expected failures the caller must check (E207).

