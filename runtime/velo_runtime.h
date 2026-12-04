#ifndef VELO_RUNTIME_H
#define VELO_RUNTIME_H

#include <stdint.h>
#include <stdbool.h>

typedef struct {
    const char* data;
    int64_t len;
} velo_string;

void velo_show_int(int64_t value);
void velo_show_double(double value);
void velo_show_float(float value);
void velo_show_bool(bool value);
void velo_show_string(velo_string value);
void velo_show_optional_int(bool has, int64_t value);
void velo_show_optional_double(bool has, double value);
void velo_show_optional_float(bool has, float value);
void velo_show_optional_bool(bool has, bool value);
void velo_show_optional_string(bool has, velo_string value);
bool velo_string_eq(velo_string a, velo_string b);
void velo_panic_div_zero(void);
void velo_panic_nil_unwrap(void);

#endif
