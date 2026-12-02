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

void velo_show_bool(bool value) {
    printf("%s\n", value ? "true" : "false");
}

void velo_show_string(velo_string value) {
    fwrite(value.data, 1, (size_t)value.len, stdout);
    putchar('\n');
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
