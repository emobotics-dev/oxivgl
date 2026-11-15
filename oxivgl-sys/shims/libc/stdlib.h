/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* The allocator LVGL calls: esp-alloc's C entry points (LV_STDLIB_CLIB). */
#ifndef OXIVGL_STDLIB_H
#define OXIVGL_STDLIB_H
#include <stddef.h>
void *malloc(size_t size);
void *realloc(void *ptr, size_t size);
void free(void *ptr);
#endif
