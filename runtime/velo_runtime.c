#include <stdio.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    const char* data;
    int64_t len;
} velo_string;

void velo_show_int(int64_t value) {
    printf("%lld\n", (long long)value);
}

static void velo_print_float_value(double value, const char* fmt) {
    char buffer[64];
    snprintf(buffer, sizeof(buffer), fmt, value);
    // Swift prints floating-point values with a visible fractional part.
    if (strchr(buffer, '.') == NULL && strchr(buffer, 'e') == NULL
        && strchr(buffer, 'E') == NULL && strchr(buffer, 'n') == NULL
        && strchr(buffer, 'i') == NULL) {
        size_t len = strlen(buffer);
        if (len + 2 < sizeof(buffer)) {
            buffer[len] = '.';
            buffer[len + 1] = '0';
            buffer[len + 2] = '\0';
        }
    }
    puts(buffer);
}

void velo_show_double(double value) {
    velo_print_float_value(value, "%.15g");
}

void velo_show_float(float value) {
    velo_print_float_value((double)value, "%.7g");
}

void velo_show_bool(bool value) {
    printf("%s\n", value ? "true" : "false");
}

void velo_show_string(velo_string value) {
    fwrite(value.data, 1, (size_t)value.len, stdout);
    putchar('\n');
}

void velo_show_optional_int(bool has, int64_t value) {
    if (!has) {
        printf("nil\n");
        return;
    }
    velo_show_int(value);
}

void velo_show_optional_double(bool has, double value) {
    if (!has) {
        printf("nil\n");
        return;
    }
    velo_show_double(value);
}

void velo_show_optional_float(bool has, float value) {
    if (!has) {
        printf("nil\n");
        return;
    }
    velo_show_float(value);
}

void velo_show_optional_bool(bool has, bool value) {
    if (!has) {
        printf("nil\n");
        return;
    }
    velo_show_bool(value);
}

void velo_show_optional_string(bool has, velo_string value) {
    if (!has) {
        printf("nil\n");
        return;
    }
    velo_show_string(value);
}

bool velo_string_eq(velo_string a, velo_string b) {
    if (a.len != b.len) return false;
    if (a.len == 0) return true;
    return memcmp(a.data, b.data, (size_t)a.len) == 0;
}

void velo_panic_div_zero(void) {
    fprintf(stderr, "runtime error: division by zero\n");
    exit(1);
}

void velo_panic_nil_unwrap(void) {
    fprintf(stderr, "runtime error: unexpectedly found nil while unwrapping an Optional value\n");
    exit(1);
}
