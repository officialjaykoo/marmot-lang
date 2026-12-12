# CSV summary

Build a CLI command `csv_summary` (CLI name `csv-summary`) that sums amounts per category of a CSV file.

## Inputs

- Argument `input_path` (required string): a file inside the workspace.
- Flag `out` (optional string, default `summary.json`): where to write the result, inside the workspace.

## Errors

- A missing `input_path` argument: exit code 2, error code `INVALID_ARGUMENTS`.
- An `input_path` that is absolute or contains `..` is outside the workspace: exit code 1, error code `PATH_OUTSIDE_WORKSPACE`.
- The file does not exist: exit code 1, error code `FILE_NOT_FOUND`.
- The header is wrong: exit code 1, error code `INVALID_HEADER`.
- A data row is malformed: exit code 1, error code `INVALID_ROW`.

On every error nothing is written to `out`.

## Reading the file

- Split the content on `"\n"` and strip one trailing `"\r"` from each line (so CRLF files work).
- Lines that are empty after trimming are ignored everywhere (before the header, between rows, at the end).
- The first remaining line is the header. It must be exactly `category,amount`; otherwise (including when there is no remaining line at all) fail with `INVALID_HEADER`.
- Every remaining line is a data row. Split it on `,` (there is no quoting). A valid row has:
  - exactly 2 fields;
  - a `category` that is not empty after trimming (the trimmed text is the category used);
  - an `amount` that, after trimming, matches the regular expression `^-?\d+(\.\d{1,2})?$` (an optional minus sign, digits, and at most 2 decimals).
- Any other row fails with `INVALID_ROW`.

## Result

Write JSON to `out`:

`{ "rows": <number of data rows>, "categories": [ { "category": <string>, "count": <number of rows>, "total": <string> } ] }`

- One entry per distinct category, sorted by category name ascending in code point order.
- `total` is the exact decimal sum of that category's amounts, as a string (amounts are money: never use floating point).
- A file with only a header has `rows` 0 and `categories` `[]`.

On success print one JSON line `{ "output_path": <out>, "rows": <number of data rows> }` to stdout and exit with 0.
