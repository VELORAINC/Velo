#ifndef VELO_RUNTIME_H
#define VELO_RUNTIME_H

#include <stdint.h>
#include <stdbool.h>

typedef struct {
    const char* data;
    int64_t len;
} velo_string;

void velo_show_int(int64_t value);
void velo_show_bool(bool value);
void velo_show_string(velo_string value);
bool velo_string_eq(velo_string a, velo_string b);
void velo_panic_div_zero(void);

#endif
