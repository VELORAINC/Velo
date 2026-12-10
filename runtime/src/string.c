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

int32_t velo_string_compare(velo_string a, velo_string b) {
    int64_t min = a.len < b.len ? a.len : b.len;
    int cmp = min > 0 ? memcmp(a.data, b.data, (size_t)min) : 0;
    if (cmp != 0) return cmp < 0 ? -1 : 1;
    if (a.len == b.len) return 0;
    return a.len < b.len ? -1 : 1;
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

velo_string velo_string_concat(velo_string a, velo_string b) {
    int64_t len = a.len + b.len;
    char* buffer = malloc((size_t)(len == 0 ? 1 : len));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    if (a.len > 0) memcpy(buffer, a.data, (size_t)a.len);
    if (b.len > 0) memcpy(buffer + a.len, b.data, (size_t)b.len);
    return velo_string_new(buffer, len);
}

velo_string velo_string_new_copy(const char* data, int64_t len) {
    return velo_string_copy(data, len);
}

char* velo_string_to_cstr(velo_string s) {
    char* buffer = malloc((size_t)(s.len + 1));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    if (s.len > 0) {
        memcpy(buffer, s.data, (size_t)s.len);
    }
    buffer[s.len] = '\0';
    return buffer;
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

int64_t velo_string_byte_len(velo_string s) {
    return s.len;
}

int64_t velo_string_char_count(velo_string s) {
    int64_t cursor = 0;
    int64_t count = 0;
    while (cursor < s.len) {
        int32_t cp = velo_string_next_char(s, &cursor);
        if (cp != 0) {
            count += 1;
        }
    }
    return count;
}

static int velo_cp_is_combining(uint32_t cp) {
    return (cp >= 0x0300 && cp <= 0x036F) || (cp >= 0x1AB0 && cp <= 0x1AFF)
        || (cp >= 0x1DC0 && cp <= 0x1DFF) || (cp >= 0x20D0 && cp <= 0x20FF)
        || (cp >= 0xFE20 && cp <= 0xFE2F);
}

static int velo_cp_width(uint32_t cp) {
    if (cp == 0) return 0;
    if (cp < 32 || (cp >= 0x7F && cp < 0xA0)) return 0;
    if (velo_cp_is_combining(cp)) return 0;
    if ((cp >= 0x1100 && cp <= 0x115F) || (cp >= 0x2E80 && cp <= 0xA4CF)
        || (cp >= 0xAC00 && cp <= 0xD7A3) || (cp >= 0xF900 && cp <= 0xFAFF)
        || (cp >= 0xFE30 && cp <= 0xFE4F) || (cp >= 0xFF00 && cp <= 0xFF60)
        || (cp >= 0xFFE0 && cp <= 0xFFE6) || (cp >= 0x1F300 && cp <= 0x1FAFF)
        || (cp >= 0x20000 && cp <= 0x3FFFD)) {
        return 2;
    }
    return 1;
}

int64_t velo_string_display_width(velo_string s) {
    int64_t cursor = 0;
    int64_t width = 0;
    while (cursor < s.len) {
        int32_t cp = velo_string_next_char(s, &cursor);
        width += velo_cp_width((uint32_t)cp);
    }
    return width;
}

int64_t velo_string_grapheme_count(velo_string s) {
    int64_t cursor = 0;
    int64_t count = 0;
    while (cursor < s.len) {
        int32_t cp = velo_string_next_char(s, &cursor);
        if (cp != 0 && !velo_cp_is_combining((uint32_t)cp)) {
            count += 1;
        }
    }
    return count;
}

int64_t velo_string_is_valid_utf8(velo_string s) {
    int64_t i = 0;
    while (i < s.len) {
        unsigned char c = (unsigned char)s.data[i];
        int need;
        uint32_t cp;
        if (c < 0x80) { i += 1; continue; }
        if ((c & 0xE0) == 0xC0) { need = 1; cp = c & 0x1F; }
        else if ((c & 0xF0) == 0xE0) { need = 2; cp = c & 0x0F; }
        else if ((c & 0xF8) == 0xF0) { need = 3; cp = c & 0x07; }
        else { return 0; }
        if (i + need >= s.len) {
            return 0;
        }
        for (int k = 1; k <= need; k++) {
            unsigned char cc = (unsigned char)s.data[i + k];
            if ((cc & 0xC0) != 0x80) return 0;
            cp = (cp << 6) | (cc & 0x3F);
        }
        if ((need == 1 && cp < 0x80) || (need == 2 && cp < 0x800)
            || (need == 3 && cp < 0x10000) || cp > 0x10FFFF
            || (cp >= 0xD800 && cp <= 0xDFFF)) {
            return 0;
        }
        i += need + 1;
    }
    return 1;
}

velo_string velo_string_substring(velo_string s, int64_t start, int64_t len) {
    if (start < 0) start = 0;
    if (start > s.len) start = s.len;
    if (len < 0) len = 0;
    if (start + len > s.len) len = s.len - start;
    return velo_string_new_copy(s.data + start, len);
}

velo_string velo_string_replace(velo_string s, velo_string from, velo_string to) {
    if (from.len == 0) {
        return velo_string_new_copy(s.data, s.len);
    }
    int64_t count = 0;
    for (int64_t i = 0; i + from.len <= s.len;) {
        if (memcmp(s.data + i, from.data, (size_t)from.len) == 0) {
            count += 1;
            i += from.len;
        } else {
            i += 1;
        }
    }
    int64_t out_len = s.len + count * (to.len - from.len);
    if (out_len < 0) out_len = 0;
    char* buffer = malloc((size_t)(out_len == 0 ? 1 : out_len));
    if (buffer == NULL) velo_out_of_memory();
    int64_t at = 0;
    for (int64_t i = 0; i < s.len;) {
        if (i + from.len <= s.len && memcmp(s.data + i, from.data, (size_t)from.len) == 0) {
            if (to.len > 0) memcpy(buffer + at, to.data, (size_t)to.len);
            at += to.len;
            i += from.len;
        } else {
            buffer[at++] = s.data[i++];
        }
    }
    velo_string out = velo_string_new_copy(buffer, at);
    free(buffer);
    return out;
}

velo_list velo_string_split(velo_string s, velo_string sep) {
    velo_list list;
    velo_list_init(&list);
    if (sep.len == 0) {
        velo_string whole = velo_string_new_copy(s.data, s.len);
        velo_list_append(&list, &whole, (int64_t)sizeof(velo_string));
        return list;
    }
    int64_t start = 0;
    for (int64_t i = 0; i + sep.len <= s.len;) {
        if (memcmp(s.data + i, sep.data, (size_t)sep.len) == 0) {
            velo_string part = velo_string_new_copy(s.data + start, i - start);
            velo_list_append(&list, &part, (int64_t)sizeof(velo_string));
            i += sep.len;
            start = i;
        } else {
            i += 1;
        }
    }
    velo_string last = velo_string_new_copy(s.data + start, s.len - start);
    velo_list_append(&list, &last, (int64_t)sizeof(velo_string));
    return list;
}

typedef struct {
    char* data;
    int64_t len;
    int64_t cap;
} velo_builder;

void* velo_builder_new(void) {
    velo_builder* b = calloc(1, sizeof(velo_builder));
    if (b == NULL) velo_out_of_memory();
    return b;
}

void velo_builder_append(void* raw, velo_string text) {
    velo_builder* b = (velo_builder*)raw;
    if (b == NULL || text.len <= 0) return;
    if (b->len + text.len > b->cap) {
        int64_t next = b->cap == 0 ? 64 : b->cap * 2;
        while (next < b->len + text.len) next *= 2;
        char* grown = realloc(b->data, (size_t)next);
        if (grown == NULL) velo_out_of_memory();
        b->data = grown;
        b->cap = next;
    }
    memcpy(b->data + b->len, text.data, (size_t)text.len);
    b->len += text.len;
}

velo_string velo_builder_build(void* raw) {
    velo_builder* b = (velo_builder*)raw;
    if (b == NULL) return velo_string_new_copy("", 0);
    return velo_string_new_copy(b->data == NULL ? "" : b->data, b->len);
}

void velo_builder_free(void* raw) {
    velo_builder* b = (velo_builder*)raw;
    if (b == NULL) return;
    free(b->data);
    free(b);
}

int64_t velo_builder_len(void* raw) {
    velo_builder* b = (velo_builder*)raw;
    return b == NULL ? 0 : b->len;
}

int64_t velo_string_char_to_byte(velo_string s, int64_t char_index) {
    if (char_index < 0) return -1;
    int64_t cursor = 0;
    int64_t index = 0;
    while (cursor < s.len) {
        if (index == char_index) {
            return cursor;
        }
        velo_string_next_char(s, &cursor);
        index += 1;
    }
    return char_index == index ? s.len : -1;
}

int64_t velo_string_byte_to_char(velo_string s, int64_t byte_index) {
    if (byte_index < 0) return -1;
    if (byte_index > s.len) return -1;
    int64_t cursor = 0;
    int64_t index = 0;
    while (cursor < byte_index && cursor < s.len) {
        velo_string_next_char(s, &cursor);
        index += 1;
    }
    return index;
}

int64_t velo_string_line_count(velo_string s) {
    int64_t lines = 1;
    for (int64_t i = 0; i < s.len; i++) {
        if (s.data[i] == '\n') {
            lines += 1;
        }
    }
    return lines;
}

velo_string velo_string_line_at(velo_string s, int64_t line) {
    if (line < 0) return velo_string_new_copy("", 0);
    int64_t current = 0;
    int64_t start = 0;
    for (int64_t i = 0; i <= s.len; i++) {
        if (i == s.len || s.data[i] == '\n') {
            if (current == line) {
                int64_t end = i;
                if (end > start && s.data[end - 1] == '\r') {
                    end -= 1;
                }
                return velo_string_new_copy(s.data + start, end - start);
            }
            current += 1;
            start = i + 1;
        }
    }
    return velo_string_new_copy("", 0);
}

int64_t velo_string_is_ascii(velo_string s) {
    for (int64_t i = 0; i < s.len; i++) {
        if ((unsigned char)s.data[i] >= 0x80) {
            return 0;
        }
    }
    return 1;
}

int64_t velo_string_is_rtl(velo_string s) {
    int64_t cursor = 0;
    while (cursor < s.len) {
        int32_t cp = velo_string_next_char(s, &cursor);
        uint32_t c = (uint32_t)cp;
        if ((c >= 0x0590 && c <= 0x05FF) || (c >= 0x0600 && c <= 0x06FF)
            || (c >= 0x0700 && c <= 0x074F) || (c >= 0x0750 && c <= 0x077F)
            || (c >= 0x0780 && c <= 0x07BF) || (c >= 0xFB1D && c <= 0xFDFF)
            || (c >= 0xFE70 && c <= 0xFEFF)) {
            return 1;
        }
    }
    return 0;
}

int64_t velo_string_has_bom(velo_string s) {
    return s.len >= 3 && (unsigned char)s.data[0] == 0xEF
        && (unsigned char)s.data[1] == 0xBB && (unsigned char)s.data[2] == 0xBF;
}

velo_string velo_string_strip_bom(velo_string s) {
    if (velo_string_has_bom(s)) {
        return velo_string_new_copy(s.data + 3, s.len - 3);
    }
    return velo_string_new_copy(s.data, s.len);
}

velo_string velo_string_normalize_newlines(velo_string s) {
    char* out = malloc((size_t)(s.len == 0 ? 1 : s.len));
    if (out == NULL) velo_out_of_memory();
    int64_t at = 0;
    for (int64_t i = 0; i < s.len; i++) {
        if (s.data[i] == '\r') {
            out[at++] = '\n';
            if (i + 1 < s.len && s.data[i + 1] == '\n') {
                i += 1;
            }
        } else {
            out[at++] = s.data[i];
        }
    }
    velo_string result = velo_string_new_copy(out, at);
    free(out);
    return result;
}

typedef struct {
    char* data;
    int64_t len;
} velo_intern_entry;

static velo_intern_entry* g_interned = NULL;
static int64_t g_interned_len = 0;
static int64_t g_interned_cap = 0;

int64_t velo_string_intern(velo_string s) {
    for (int64_t i = 0; i < g_interned_len; i++) {
        if (g_interned[i].len == s.len
            && (s.len == 0 || memcmp(g_interned[i].data, s.data, (size_t)s.len) == 0)) {
            return i;
        }
    }
    if (g_interned_len == g_interned_cap) {
        int64_t next = g_interned_cap == 0 ? 64 : g_interned_cap * 2;
        velo_intern_entry* grown = realloc(g_interned, (size_t)next * sizeof(velo_intern_entry));
        if (grown == NULL) velo_out_of_memory();
        g_interned = grown;
        g_interned_cap = next;
    }
    char* copy = malloc((size_t)(s.len == 0 ? 1 : s.len));
    if (copy == NULL) velo_out_of_memory();
    if (s.len > 0) memcpy(copy, s.data, (size_t)s.len);
    g_interned[g_interned_len].data = copy;
    g_interned[g_interned_len].len = s.len;
    g_interned_len += 1;
    return g_interned_len - 1;
}

velo_string velo_string_intern_lookup(int64_t id) {
    if (id < 0 || id >= g_interned_len) {
        return velo_string_new_copy("", 0);
    }
    return velo_string_new_copy(g_interned[id].data, g_interned[id].len);
}

int64_t velo_string_intern_count(void) {
    return g_interned_len;
}
