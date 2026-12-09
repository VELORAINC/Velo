/* Program entry helpers, output, and class type checks. */
#include "velo_rt.h"

#include <stdio.h>
#include <string.h>

static void velo_print_float_value(double value, const char* fmt) {
    char buffer[64];
    snprintf(buffer, sizeof(buffer), fmt, value);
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
    fputs(buffer, stdout);
}

void velo_show_int(int64_t value) {
    printf("%lld\n", (long long)value);
}

void velo_show_uint(uint64_t value) {
    printf("%llu\n", (unsigned long long)value);
}

void velo_show_double(double value) {
    velo_print_float_value(value, "%.15g");
    putchar('\n');
}

void velo_show_float(float value) {
    velo_print_float_value((double)value, "%.7g");
    putchar('\n');
}

void velo_show_bool(bool value) {
    printf("%s\n", value ? "true" : "false");
}

void velo_show_char(int32_t value) {
    velo_string s = velo_to_string_char(value);
    fwrite(s.data, 1, (size_t)s.len, stdout);
    putchar('\n');
}

void velo_show_string(velo_string value) {
    fwrite(value.data, 1, (size_t)value.len, stdout);
    putchar('\n');
}

void velo_show_nil(void) {
    printf("nil\n");
}

void velo_show_optional_int(bool has, int64_t value) {
    if (has) {
        velo_show_int(value);
    } else {
        velo_show_nil();
    }
}

void velo_show_optional_double(bool has, double value) {
    if (has) {
        velo_show_double(value);
    } else {
        velo_show_nil();
    }
}

void velo_show_optional_float(bool has, float value) {
    if (has) {
        velo_show_float(value);
    } else {
        velo_show_nil();
    }
}

void velo_show_optional_bool(bool has, bool value) {
    if (has) {
        velo_show_bool(value);
    } else {
        velo_show_nil();
    }
}

void velo_show_optional_string(bool has, velo_string value) {
    if (has) {
        velo_show_string(value);
    } else {
        velo_show_nil();
    }
}

bool velo_class_is(void* meta, int64_t target_id) {
    while (meta != NULL) {
        velo_class_meta* info = (velo_class_meta*)meta;
        if (info->class_id == target_id) {
            return true;
        }
        meta = info->parent;
    }
    return false;
}
