/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* Format macros for <stdint.h>'s types, derived from the type each compiler predefines:
 * GCC makes int32_t a `long int`, esp-clang may not, and intptr_t is `int` under both. */
#ifndef OXIVGL_INTTYPES_H
#define OXIVGL_INTTYPES_H
#include <stdint.h>

/* newlib's _intsup.h method: spell the type as arithmetic, where `long` adds 4. */
#define signed +0
#define unsigned +0
#define char +0
#define short +1
#define int +2
#define long +4
#if (__INT32_TYPE__) == 4 || (__INT32_TYPE__) == 6
#define OXIVGL_PRI32 "l"
#else
#define OXIVGL_PRI32 ""
#endif
#if (__INTPTR_TYPE__) == 4 || (__INTPTR_TYPE__) == 6
#define OXIVGL_PRIPTR "l"
#else
#define OXIVGL_PRIPTR ""
#endif
#if (__INT8_TYPE__) != 0 || ((__INT16_TYPE__) != 1 && (__INT16_TYPE__) != 3) || (__INT64_TYPE__) != 10
#error "int8_t, int16_t, int64_t are not signed char, short, long long: PRI* would be wrong"
#endif
#undef signed
#undef unsigned
#undef char
#undef short
#undef int
#undef long

#define PRId8 "hhd"
#define PRIi8 "hhi"
#define PRIu8 "hhu"
#define PRIx8 "hhx"
#define PRIX8 "hhX"
#define PRId16 "hd"
#define PRIi16 "hi"
#define PRIu16 "hu"
#define PRIx16 "hx"
#define PRIX16 "hX"
#define PRId32 OXIVGL_PRI32 "d"
#define PRIi32 OXIVGL_PRI32 "i"
#define PRIu32 OXIVGL_PRI32 "u"
#define PRIx32 OXIVGL_PRI32 "x"
#define PRIX32 OXIVGL_PRI32 "X"
#define PRId64 "lld"
#define PRIi64 "lli"
#define PRIu64 "llu"
#define PRIx64 "llx"
#define PRIX64 "llX"
#define PRIdPTR OXIVGL_PRIPTR "d"
#define PRIuPTR OXIVGL_PRIPTR "u"
#define PRIxPTR OXIVGL_PRIPTR "x"
#endif
