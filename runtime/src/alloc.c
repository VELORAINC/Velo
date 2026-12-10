/* Lists and ordered maps. Both share the same header layout. */
#include "velo_rt.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static bool velo_key_eq(const void* a, const void* b, int64_t size, int32_t kind);

typedef bool (*velo_key_eq_fn)(const void*, const void*);
typedef int (*velo_key_cmp_fn)(const void*, const void*);
static velo_key_eq_fn g_key_eq_fn = NULL;
static velo_key_cmp_fn g_key_cmp_fn = NULL;

void velo_key_eq_use(void* fn) {
    g_key_eq_fn = (velo_key_eq_fn)fn;
}

void velo_list_sort_use(void* fn) {
    g_key_cmp_fn = (velo_key_cmp_fn)fn;
}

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

void velo_list_remove_at(velo_list* list, int64_t index) {
    if (index < 0 || index >= list->len) {
        fprintf(stderr, "runtime error: index %lld out of range (length %lld)\n",
                (long long)index, (long long)list->len);
        exit(1);
    }
    char* base = (char*)list->data;
    int64_t stride = list->stride;
    if (index + 1 < list->len) {
        memmove(base + index * stride, base + (index + 1) * stride,
                (size_t)((list->len - index - 1) * stride));
    }
    list->len -= 1;
}

void velo_list_insert_at(velo_list* list, int64_t index, const void* value, int64_t stride) {
    if (index < 0 || index > list->len) {
        fprintf(stderr, "runtime error: index %lld out of range (length %lld)\n",
                (long long)index, (long long)list->len);
        exit(1);
    }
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
    char* base = (char*)list->data;
    if (index < list->len) {
        memmove(base + (index + 1) * stride, base + index * stride,
                (size_t)((list->len - index) * stride));
    }
    memcpy(base + index * stride, value, (size_t)stride);
    list->len += 1;
}

static bool velo_list_elem_eq(const void* a, const void* b, int64_t size, int32_t kind) {
    return velo_key_eq(a, b, size, kind);
}

int64_t velo_list_index_of(velo_list* list, const void* value, int64_t stride, int32_t kind) {
    for (int64_t i = 0; i < list->len; i++) {
        const void* entry = (const char*)list->data + i * list->stride;
        if (velo_list_elem_eq(entry, value, stride, kind)) {
            return i;
        }
    }
    return -1;
}

bool velo_list_contains(velo_list* list, const void* value, int64_t stride, int32_t kind) {
    return velo_list_index_of(list, value, stride, kind) >= 0;
}

void velo_map_init(velo_map* map) {
    velo_list_init(map);
}

static bool velo_key_eq(const void* a, const void* b, int64_t size, int32_t kind) {
    switch (kind) {
        case 1: { /* signed integer */
            if (size == 1) { int8_t x, y; memcpy(&x, a, 1); memcpy(&y, b, 1); return x == y; }
            if (size == 2) { int16_t x, y; memcpy(&x, a, 2); memcpy(&y, b, 2); return x == y; }
            if (size == 4) { int32_t x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return x == y; }
            int64_t x, y; memcpy(&x, a, 8); memcpy(&y, b, 8); return x == y;
        }
        case 2: { /* unsigned integer */
            if (size == 1) { uint8_t x, y; memcpy(&x, a, 1); memcpy(&y, b, 1); return x == y; }
            if (size == 2) { uint16_t x, y; memcpy(&x, a, 2); memcpy(&y, b, 2); return x == y; }
            if (size == 4) { uint32_t x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return x == y; }
            uint64_t x, y; memcpy(&x, a, 8); memcpy(&y, b, 8); return x == y;
        }
        case 3: { /* float */
            float x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return x == y;
        }
        case 4: { /* double */
            double x, y; memcpy(&x, a, 8); memcpy(&y, b, 8); return x == y;
        }
        case 5: { /* string */
            velo_string x, y; memcpy(&x, a, sizeof(velo_string)); memcpy(&y, b, sizeof(velo_string));
            return velo_string_eq(x, y);
        }
        case 6: { /* character */
            uint32_t x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return x == y;
        }
        case 7: { /* bool */
            bool x, y; memcpy(&x, a, 1); memcpy(&y, b, 1); return x == y;
        }
        case 100: { /* synthesized structural equality */
            if (g_key_eq_fn != NULL) {
                return g_key_eq_fn(a, b);
            }
            return memcmp(a, b, (size_t)size) == 0;
        }
        default:
            return memcmp(a, b, (size_t)size) == 0;
    }
}

static void* velo_map_find(velo_map* map, const void* key, int64_t key_size, int64_t val_size,
                           int32_t kind) {
    int64_t stride = key_size + val_size;
    for (int64_t i = 0; i < map->len; i++) {
        void* entry = (char*)map->data + i * stride;
        if (velo_key_eq(entry, key, key_size, kind)) {
            return (char*)entry + key_size;
        }
    }
    return NULL;
}

void velo_map_set(velo_map* map, const void* key, const void* value, int64_t key_size,
                  int64_t val_size, int32_t kind) {
    void* existing = velo_map_find(map, key, key_size, val_size, kind);
    if (existing != NULL) {
        memcpy(existing, value, (size_t)val_size);
        return;
    }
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

void* velo_map_get(velo_map* map, const void* key, int64_t key_size, int64_t val_size,
                   int32_t kind) {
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

void velo_map_remove(velo_map* map, const void* key, int64_t key_size, int64_t val_size,
                     int32_t kind) {
    int64_t stride = key_size + val_size;
    for (int64_t i = 0; i < map->len; i++) {
        void* entry = (char*)map->data + i * stride;
        if (velo_key_eq(entry, key, key_size, kind)) {
            if (i + 1 < map->len) {
                memmove(entry, (char*)entry + stride,
                        (size_t)((map->len - i - 1) * stride));
            }
            map->len -= 1;
            return;
        }
    }
}

bool velo_map_contains(velo_map* map, const void* key, int64_t key_size, int64_t val_size,
                       int32_t kind) {
    return velo_map_find(map, key, key_size, val_size, kind) != NULL;
}

static int g_list_sort_kind = 0;
static int64_t g_list_sort_size = 8;

static int velo_list_sort_compare(const void* a, const void* b) {
    switch (g_list_sort_kind) {
        case 1: {
            if (g_list_sort_size == 1) { int8_t x, y; memcpy(&x, a, 1); memcpy(&y, b, 1); return (x > y) - (x < y); }
            if (g_list_sort_size == 2) { int16_t x, y; memcpy(&x, a, 2); memcpy(&y, b, 2); return (x > y) - (x < y); }
            if (g_list_sort_size == 4) { int32_t x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return (x > y) - (x < y); }
            int64_t x, y; memcpy(&x, a, 8); memcpy(&y, b, 8); return (x > y) - (x < y);
        }
        case 2: {
            if (g_list_sort_size == 1) { uint8_t x, y; memcpy(&x, a, 1); memcpy(&y, b, 1); return (x > y) - (x < y); }
            if (g_list_sort_size == 2) { uint16_t x, y; memcpy(&x, a, 2); memcpy(&y, b, 2); return (x > y) - (x < y); }
            if (g_list_sort_size == 4) { uint32_t x, y; memcpy(&x, a, 4); memcpy(&y, b, 4); return (x > y) - (x < y); }
            uint64_t x, y; memcpy(&x, a, 8); memcpy(&y, b, 8); return (x > y) - (x < y);
        }
        case 5: {
            velo_string x, y;
            memcpy(&x, a, sizeof(velo_string));
            memcpy(&y, b, sizeof(velo_string));
            int64_t min = x.len < y.len ? x.len : y.len;
            int cmp = min > 0 ? memcmp(x.data, y.data, (size_t)min) : 0;
            if (cmp != 0) return cmp;
            return (x.len > y.len) - (x.len < y.len);
        }
        case 6: {
            int32_t x = 0, y = 0;
            memcpy(&x, a, sizeof(int32_t));
            memcpy(&y, b, sizeof(int32_t));
            return (x > y) - (x < y);
        }
        case 7: {
            int x = 0, y = 0;
            memcpy(&x, a, sizeof(int));
            memcpy(&y, b, sizeof(int));
            return (x > y) - (x < y);
        }
        case 3: {
            float x = 0, y = 0;
            memcpy(&x, a, sizeof(float));
            memcpy(&y, b, sizeof(float));
            return (x > y) - (x < y);
        }
        case 4: {
            double x = 0, y = 0;
            memcpy(&x, a, sizeof(double));
            memcpy(&y, b, sizeof(double));
            return (x > y) - (x < y);
        }
        case 100: {
            return g_key_cmp_fn != NULL ? g_key_cmp_fn(a, b) : 0;
        }
        default:
            return 0;
    }
}

void velo_list_sort(velo_list* list, int32_t kind, int64_t elem_size) {
    if (list->len < 2 || list->stride <= 0) {
        return;
    }
    g_list_sort_kind = kind;
    g_list_sort_size = elem_size;
    qsort(list->data, (size_t)list->len, (size_t)list->stride, velo_list_sort_compare);
}

void velo_list_reverse(velo_list* list) {
    if (list->len < 2 || list->stride <= 0) {
        return;
    }
    char* data = (char*)list->data;
    int64_t stride = list->stride;
    char* temp = malloc((size_t)stride);
    if (temp == NULL) {
        velo_out_of_memory();
    }
    for (int64_t i = 0; i < list->len / 2; i++) {
        int64_t j = list->len - 1 - i;
        memcpy(temp, data + i * stride, (size_t)stride);
        memcpy(data + i * stride, data + j * stride, (size_t)stride);
        memcpy(data + j * stride, temp, (size_t)stride);
    }
    free(temp);
}
