#include <stdio.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    const char* data;
    int64_t len;
} velo_string;

typedef struct {
    void* data;
    int64_t len;
    int64_t cap;
    int64_t stride;
} velo_list;

typedef velo_list velo_map;

velo_string velo_to_string_char(int32_t value);

static void velo_out_of_memory(void) {
    fprintf(stderr, "runtime error: out of memory\n");
    exit(1);
}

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

bool velo_string_eq(velo_string a, velo_string b) {
    if (a.len != b.len) return false;
    if (a.len == 0) return true;
    return memcmp(a.data, b.data, (size_t)a.len) == 0;
}

// Decodes the next UTF-8 scalar starting at *cursor and advances the cursor.
// Malformed sequences yield U+FFFD and advance one byte.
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

void velo_panic_div_zero(void) {
    fprintf(stderr, "runtime error: division by zero\n");
    exit(1);
}

void velo_panic_nil_unwrap(void) {
    fprintf(stderr, "runtime error: unexpectedly found nil while unwrapping an Optional value\n");
    exit(1);
}

typedef struct {
    int64_t class_id;
    void* parent;
} velo_class_meta;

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

void velo_panic_bad_cast(void) {
    fprintf(stderr, "runtime error: invalid class cast\n");
    exit(1);
}

// ---------------------------------------------------------------------------
// String formatting helpers used by interpolation and collection printing.
// ---------------------------------------------------------------------------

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
    snprintf(buffer, sizeof(buffer), "%.15g", value);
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
    return velo_string_copy(buffer, (int64_t)strlen(buffer));
}

velo_string velo_to_string_float(float value) {
    char buffer[64];
    snprintf(buffer, sizeof(buffer), "%.7g", (double)value);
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

// ---------------------------------------------------------------------------
// Dynamic lists and ordered maps. Both share the same header layout.
// ---------------------------------------------------------------------------

void velo_list_init(velo_list* list) {
    list->data = NULL;
    list->len = 0;
    list->cap = 0;
    list->stride = 0;
}

void velo_list_append(velo_list* list, const void* value, int64_t stride) {
    if (stride <= 0) {
        return;
    }
    list->stride = stride;
    if (list->len == list->cap) {
        int64_t next = list->cap == 0 ? 4 : list->cap * 2;
        void* data = realloc(list->data, (size_t)(next * stride));
        if (data == NULL) {
            velo_out_of_memory();
        }
        list->data = data;
        list->cap = next;
    }
    memcpy((char*)list->data + list->len * stride, value, (size_t)stride);
    list->len += 1;
}

void* velo_list_at(velo_list* list, int64_t index) {
    if (index < 0 || index >= list->len) {
        fprintf(stderr, "runtime error: index %lld out of range (length %lld)\n",
                (long long)index, (long long)list->len);
        exit(1);
    }
    return (char*)list->data + index * list->stride;
}

int64_t velo_list_len(velo_list* list) {
    return list->len;
}

void velo_map_init(velo_map* map) {
    velo_list_init(map);
}

static bool velo_key_eq(const void* a, const void* b, int64_t size, int32_t kind) {
    switch (kind) {
        case 1: { // signed integer
            if (size == 1) { int8_t x, y; memcpy(&x, a, 1); memcpy(&y, b, 1); return x == y; }
            if (size == 2) { int16_t x, y; memcpy(&x, a, 2); memcpy(&y, b, 2); return x == y; }
            if (size == 4) { int32_t x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return x == y; }
            int64_t x, y; memcpy(&x, a, 8); memcpy(&y, b, 8); return x == y;
        }
        case 2: { // unsigned integer
            if (size == 1) { uint8_t x, y; memcpy(&x, a, 1); memcpy(&y, b, 1); return x == y; }
            if (size == 2) { uint16_t x, y; memcpy(&x, a, 2); memcpy(&y, b, 2); return x == y; }
            if (size == 4) { uint32_t x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return x == y; }
            uint64_t x, y; memcpy(&x, a, 8); memcpy(&y, b, 8); return x == y;
        }
        case 3: { // float
            float x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return x == y;
        }
        case 4: { // double
            double x, y; memcpy(&x, a, 8); memcpy(&y, b, 8); return x == y;
        }
        case 5: { // string
            velo_string x, y; memcpy(&x, a, sizeof(velo_string)); memcpy(&y, b, sizeof(velo_string));
            return velo_string_eq(x, y);
        }
        case 6: { // character
            uint32_t x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return x == y;
        }
        case 7: { // bool
            bool x, y; memcpy(&x, a, 1); memcpy(&y, b, 1); return x == y;
        }
        default:
            return memcmp(a, b, (size_t)size) == 0;
    }
}

static void* velo_map_find(velo_map* map, const void* key, int64_t key_size, int64_t val_size, int32_t kind) {
    int64_t stride = key_size + val_size;
    for (int64_t i = 0; i < map->len; i++) {
        void* entry = (char*)map->data + i * stride;
        if (velo_key_eq(entry, key, key_size, kind)) {
            return (char*)entry + key_size;
        }
    }
    return NULL;
}

void velo_map_set(velo_map* map, const void* key, const void* value, int64_t key_size, int64_t val_size, int32_t kind) {
    void* existing = velo_map_find(map, key, key_size, val_size, kind);
    if (existing != NULL) {
        memcpy(existing, value, (size_t)val_size);
        return;
    }
    velo_list entry;
    entry.data = NULL;
    entry.len = 0;
    entry.cap = 0;
    entry.stride = 0;
    // Append key and value contiguously by growing through the list header.
    if (map->len == map->cap) {
        int64_t next = map->cap == 0 ? 4 : map->cap * 2;
        void* data = realloc(map->data, (size_t)(next * (key_size + val_size)));
        if (data == NULL) {
            velo_out_of_memory();
        }
        map->data = data;
        map->cap = next;
    }
    map->stride = key_size + val_size;
    char* slot = (char*)map->data + map->len * (key_size + val_size);
    memcpy(slot, key, (size_t)key_size);
    memcpy(slot + key_size, value, (size_t)val_size);
    map->len += 1;
}

void* velo_map_get(velo_map* map, const void* key, int64_t key_size, int64_t val_size, int32_t kind) {
    return velo_map_find(map, key, key_size, val_size, kind);
}

void* velo_map_entry_key(velo_map* map, int64_t index) {
    if (index < 0 || index >= map->len) {
        return NULL;
    }
    return (char*)map->data + index * map->stride;
}

void* velo_map_entry_val(velo_map* map, int64_t index, int64_t key_size) {
    char* key = (char*)velo_map_entry_key(map, index);
    return key == NULL ? NULL : key + key_size;
}

int64_t velo_map_len(velo_map* map) {
    return map->len;
}
