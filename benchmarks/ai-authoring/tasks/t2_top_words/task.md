# Top words

## Function `top_words`

Input:

- `text`: string.
- `limit`: int.

If `limit` is below 1 or above 50, fail with the domain error `INVALID_LIMIT`.

Otherwise:

1. Lowercase the text.
2. Split it into words. A word is a maximal run of the ASCII characters `a`-`z` and `0`-`9`. Every other character (spaces, punctuation, `_`, `-`, digits-adjacent symbols, and all non-ASCII characters including accented letters) separates words.
3. Drop words shorter than 2 characters.
4. Count the occurrences of each remaining word.
5. Sort the distinct words by count descending; words with equal counts are ordered by the word ascending in code point order.

Output: `{ total_words: int, unique_words: int, top: [{ word: string, count: int }] }`

- `total_words` is the number of kept words including repeats.
- `unique_words` is the number of distinct kept words.
- `top` holds the first `limit` entries of the sorted list (fewer if there are fewer distinct words).

Empty text, or text with no kept words, gives `total_words` 0, `unique_words` 0 and `top` `[]`.
