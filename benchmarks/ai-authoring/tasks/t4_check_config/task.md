# Config checker

## Function `check_config`

Input: `text` (string), the raw text of a JSON document.

The function never fails with a domain error. It returns `{ valid: boolean, errors: [{ path: string, code: string }] }`. `valid` is true exactly when `errors` is empty.

Whole-document problems; each returns exactly one error and nothing else:

- `text` is not valid JSON (including empty text): `[{ path: "", code: "INVALID_JSON" }]`.
- The top-level JSON value is not an object (arrays, `null`, numbers, strings and booleans are not objects): `[{ path: "", code: "NOT_OBJECT" }]`.

Otherwise check the following fields and report errors in exactly this order:

1. `name` (required), path `"name"`, at most one error:
   - missing: `MISSING_FIELD`
   - present but not a string (`null` counts as the wrong type): `WRONG_TYPE`
   - a string that is empty after trimming whitespace: `EMPTY_STRING`
2. `port` (required), path `"port"`, at most one error:
   - missing: `MISSING_FIELD`
   - present but not a number (`null`, strings such as `"80"`, booleans, ... are the wrong type): `WRONG_TYPE`
   - a number that is not an integer (such as `3.5`): `NOT_INTEGER`
   - an integer below 1 or above 65535: `OUT_OF_RANGE`
3. `tags` (optional):
   - present but not an array (`null` counts): one error `WRONG_TYPE`, path `"tags"`
   - an array: each item that is not a string gives an error `WRONG_TYPE` with path `"tags.<index>"` (zero-based index, for example `"tags.2"`), in index order
4. Every other top-level key (any key except `name`, `port`, `tags`) gives an error `UNKNOWN_FIELD` whose path is the key itself. These errors are ordered by key in code point order.

A field with no problem adds no error.
