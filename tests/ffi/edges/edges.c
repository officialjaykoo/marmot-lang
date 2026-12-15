/* A C library with awkward answers, for tests/ffi/edges (built by crates/marmot-cli/tests/ffi.rs). */
#include <math.h>
#include <stdint.h>
#include <string.h>

/* bytes that are not UTF-8: 0xFF, a lone continuation byte, a cut-off 3-byte sequence */
const char *bad_utf8(void) { return "\xff" "A" "\x80" "B" "\xe2\x82"; }
const char *null_str(void) { return 0; }
const char *empty_str(void) { return ""; }

/* a C `bool` result whose byte is 2 (not 0 or 1); the upper bytes of the register are junk */
uint64_t bool_two(void) { return 0x5a5a5a5a5a5a5a02ull; }
uint64_t bool_zero_junk(void) { return 0x5a5a5a5a5a5a5a00ull; }
int64_t from_bool(_Bool b) { return b ? 1 : 0; }

double nan_d(void) { return NAN; }
double inf_d(void) { return INFINITY; }
double neg_zero(void) { return -0.0; }
int64_t is_nan(double x) { return isnan(x) ? 1 : 0; }

int64_t max_i(void) { return INT64_MAX; }
int64_t min_i(void) { return INT64_MIN; }
int64_t add_one(int64_t x) { return x + 1; }

/* a result in a buffer C changes later: marmot must have copied it */
static char buf[16] = "first";
const char *buf_get(void) { return buf; }
int64_t buf_set(const char *s) {
  strncpy(buf, s, sizeof buf - 1);
  return (int64_t)strlen(buf);
}

/* the argument's bytes as C sees them */
int64_t byte_len(const char *s) { return (int64_t)strlen(s); }
int64_t first_byte(const char *s) { return (unsigned char)s[0]; }
/* returns its argument: the copy marmot passed is still alive while the result is read */
const char *echo(const char *s) { return s; }

/* typed arrays: a pointer to the elements (C only reads them) */
double sum_f64(const double *p, int64_t n) {
  double s = 0;
  for (int64_t i = 0; i < n; i++) s += p[i];
  return s;
}
int64_t sum_u8(const uint8_t *p, int64_t n) {
  int64_t s = 0;
  for (int64_t i = 0; i < n; i++) s += p[i];
  return s;
}
int64_t sum_i32(const int32_t *p, int64_t n) {
  int64_t s = 0;
  for (int64_t i = 0; i < n; i++) s += p[i];
  return s;
}
double first_f32(const float *p) { return p[0]; }
