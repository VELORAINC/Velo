/* Strings, formatting, and UTF-8 decoding. */
#include "velo_rt.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static velo_string velo_string_new(const char* data, int64_t len) {
    velo_string s;
    s.data = data;
    s.len = len;
    return s;
}

static velo_string velo_string_copy(const char* data, int64_t len) {
    char* buffer = malloc((size_t)(len == 0 ? 1 : len));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    if (len > 0) {
        memcpy(buffer, data, (size_t)len);
    }
    return velo_string_new(buffer, len);
}

static void velo_format_float(double value, const char* fmt, char* buffer, size_t size) {
    snprintf(buffer, size, fmt, value);
    /* Swift prints floating-point values with a visible fractional part. */
    if (strchr(buffer, '.') == NULL && strchr(buffer, 'e') == NULL
        && strchr(buffer, 'E') == NULL && strchr(buffer, 'n') == NULL
        && strchr(buffer, 'i') == NULL) {
        size_t len = strlen(buffer);
        if (len + 2 < size) {
            buffer[len] = '.';
            buffer[len + 1] = '0';
            buffer[len + 2] = '\0';
        }
    }
}

bool velo_string_eq(velo_string a, velo_string b) {
    if (a.len != b.len) return false;
    if (a.len == 0) return true;
    return memcmp(a.data, b.data, (size_t)a.len) == 0;
}

/* Decodes the next UTF-8 scalar starting at *cursor and advances the cursor.
 * Malformed sequences yield U+FFFD and advance one byte. */
int32_t velo_string_next_char(velo_string s, int64_t* cursor) {
    int64_t i = *cursor;
    if (i < 0 || i >= s.len) {
        return 0;
    }
    const unsigned char* data = (const unsigned char*)s.data;
    unsigned char c = data[i];
    int32_t cp;
    int64_t advance;
    if (c < 0x80) {
        cp = (int32_t)c;
        advance = 1;
    } else if ((c & 0xE0) == 0xC0 && i + 1 < s.len) {
        cp = ((int32_t)(c & 0x1F) << 6) | (int32_t)(data[i + 1] & 0x3F);
        advance = 2;
    } else if ((c & 0xF0) == 0xE0 && i + 2 < s.len) {
        cp = ((int32_t)(c & 0x0F) << 12)
            | ((int32_t)(data[i + 1] & 0x3F) << 6)
            | (int32_t)(data[i + 2] & 0x3F);
        advance = 3;
    } else if ((c & 0xF8) == 0xF0 && i + 3 < s.len) {
        cp = ((int32_t)(c & 0x07) << 18)
            | ((int32_t)(data[i + 1] & 0x3F) << 12)
            | ((int32_t)(data[i + 2] & 0x3F) << 6)
            | (int32_t)(data[i + 3] & 0x3F);
        advance = 4;
    } else {
        cp = 0xFFFD;
        advance = 1;
    }
    *cursor = i + advance;
    return cp;
}

velo_string velo_string_concat(velo_string a, velo_string b) {    int64_t len = a.len + b.len;
    char* buffer = malloc((size_t)(len == 0 ? 1 : len));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    if (a.len > 0) memcpy(buffer, a.data, (size_t)a.len);
    if (b.len > 0) memcpy(buffer + a.len, b.data, (size_t)b.len);
    return velo_string_new(buffer, len);
}

bool velo_string_has_prefix(velo_string s, velo_string prefix) {
    if (prefix.len > s.len) return false;
    if (prefix.len == 0) return true;
    return memcmp(s.data, prefix.data, (size_t)prefix.len) == 0;
}

bool velo_string_has_suffix(velo_string s, velo_string suffix) {
    if (suffix.len > s.len) return false;
    if (suffix.len == 0) return true;
    return memcmp(s.data + (s.len - suffix.len), suffix.data, (size_t)suffix.len) == 0;
}

bool velo_string_contains(velo_string s, velo_string needle) {
    if (needle.len == 0) return true;
    if (needle.len > s.len) return false;
    int64_t last = s.len - needle.len;
    for (int64_t i = 0; i <= last; i++) {
        if (memcmp(s.data + i, needle.data, (size_t)needle.len) == 0) {
            return true;
        }
    }
    return false;
}

int64_t velo_string_index_of(velo_string s, velo_string needle) {
    if (needle.len == 0) return 0;
    if (needle.len > s.len) return -1;
    int64_t last = s.len - needle.len;
    for (int64_t i = 0; i <= last; i++) {
        if (memcmp(s.data + i, needle.data, (size_t)needle.len) == 0) {
            return i;
        }
    }
    return -1;
}

static velo_string velo_string_map_case(velo_string s, bool upper) {
    char* buffer = malloc((size_t)(s.len == 0 ? 1 : s.len));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    for (int64_t i = 0; i < s.len; i++) {
        char c = s.data[i];
        if (upper && c >= 'a' && c <= 'z') {
            c = (char)(c - 'a' + 'A');
        } else if (!upper && c >= 'A' && c <= 'Z') {
            c = (char)(c - 'A' + 'a');
        }
        buffer[i] = c;
    }
    return velo_string_new(buffer, s.len);
}

velo_string velo_string_uppercase(velo_string s) {
    return velo_string_map_case(s, true);
}

velo_string velo_string_lowercase(velo_string s) {
    return velo_string_map_case(s, false);
}

velo_string velo_string_trim(velo_string s) {
    int64_t start = 0;
    int64_t end = s.len;
    while (start < end) {
        char c = s.data[start];
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
            start += 1;
        } else {
            break;
        }
    }
    while (end > start) {
        char c = s.data[end - 1];
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
            end -= 1;
        } else {
            break;
        }
    }
    return velo_string_copy(s.data + start, end - start);
}

velo_string velo_to_string_int(int64_t value) {
    char buffer[32];
    int n = snprintf(buffer, sizeof(buffer), "%lld", (long long)value);
    return velo_string_copy(buffer, n);
}

velo_string velo_to_string_uint(uint64_t value) {
    char buffer[32];
    int n = snprintf(buffer, sizeof(buffer), "%llu", (unsigned long long)value);
    return velo_string_copy(buffer, n);
}

velo_string velo_to_string_double(double value) {
    char buffer[64];
    velo_format_float(value, "%.15g", buffer, sizeof(buffer));
    return velo_string_copy(buffer, (int64_t)strlen(buffer));
}

velo_string velo_to_string_float(float value) {
    char buffer[64];
    velo_format_float((double)value, "%.7g", buffer, sizeof(buffer));
    return velo_string_copy(buffer, (int64_t)strlen(buffer));
}

velo_string velo_to_string_bool(bool value) {
    return value ? velo_string_new("true", 4) : velo_string_new("false", 5);
}

velo_string velo_to_string_char(int32_t value) {
    char buffer[4];
    uint32_t c = (uint32_t)value;
    int n = 0;
    if (c < 0x80) {
        buffer[n++] = (char)c;
    } else if (c < 0x800) {
        buffer[n++] = (char)(0xC0 | (c >> 6));
        buffer[n++] = (char)(0x80 | (c & 0x3F));
    } else if (c < 0x10000) {
        buffer[n++] = (char)(0xE0 | (c >> 12));
        buffer[n++] = (char)(0x80 | ((c >> 6) & 0x3F));
        buffer[n++] = (char)(0x80 | (c & 0x3F));
    } else {
        buffer[n++] = (char)(0xF0 | (c >> 18));
        buffer[n++] = (char)(0x80 | ((c >> 12) & 0x3F));
        buffer[n++] = (char)(0x80 | ((c >> 6) & 0x3F));
        buffer[n++] = (char)(0x80 | (c & 0x3F));
    }
    return velo_string_copy(buffer, n);
}
