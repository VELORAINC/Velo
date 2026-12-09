/*
 * Velo runtime ABI.
 *
 * This header is the contract between generated LLVM IR and the C runtime.
 * Bump VELO_RT_ABI_VERSION whenever a layout or symbol changes.
 */
#ifndef VELO_RT_H
#define VELO_RT_H

#include <stdbool.h>
#include <stdint.h>

#define VELO_RT_ABI_VERSION 1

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

typedef struct {
    int64_t class_id;
    void* parent;
} velo_class_meta;

/* Output */
void velo_show_int(int64_t value);
void velo_show_uint(uint64_t value);
void velo_show_double(double value);
void velo_show_float(float value);
void velo_show_bool(bool value);
void velo_show_char(int32_t value);
void velo_show_string(velo_string value);
void velo_show_nil(void);
void velo_show_optional_int(bool has, int64_t value);
void velo_show_optional_double(bool has, double value);
void velo_show_optional_float(bool has, float value);
void velo_show_optional_bool(bool has, bool value);
void velo_show_optional_string(bool has, velo_string value);

/* Strings */
bool velo_string_eq(velo_string a, velo_string b);
int32_t velo_string_next_char(velo_string s, int64_t* cursor);
velo_string velo_string_concat(velo_string a, velo_string b);
bool velo_string_has_prefix(velo_string s, velo_string prefix);
bool velo_string_has_suffix(velo_string s, velo_string suffix);
bool velo_string_contains(velo_string s, velo_string needle);
int64_t velo_string_index_of(velo_string s, velo_string needle);
velo_string velo_string_uppercase(velo_string s);
velo_string velo_string_lowercase(velo_string s);
velo_string velo_string_trim(velo_string s);
velo_string velo_to_string_int(int64_t value);
velo_string velo_to_string_uint(uint64_t value);
velo_string velo_to_string_double(double value);
velo_string velo_to_string_float(float value);
velo_string velo_to_string_bool(bool value);
velo_string velo_to_string_char(int32_t value);

/* Collections */
void velo_list_init(velo_list* list);
void velo_list_append(velo_list* list, const void* value, int64_t stride);
void* velo_list_at(velo_list* list, int64_t index);
int64_t velo_list_len(velo_list* list);
void velo_list_remove_at(velo_list* list, int64_t index);
void velo_list_insert_at(velo_list* list, int64_t index, const void* value, int64_t stride);
int64_t velo_list_index_of(velo_list* list, const void* value, int64_t stride, int32_t kind);
bool velo_list_contains(velo_list* list, const void* value, int64_t stride, int32_t kind);

void velo_map_init(velo_map* map);
void velo_map_set(velo_map* map, const void* key, const void* value, int64_t key_size,
                  int64_t val_size, int32_t kind);
void* velo_map_get(velo_map* map, const void* key, int64_t key_size, int64_t val_size,
                   int32_t kind);
void* velo_map_entry_key(velo_map* map, int64_t index);
void* velo_map_entry_val(velo_map* map, int64_t index, int64_t key_size);
int64_t velo_map_len(velo_map* map);
void velo_map_remove(velo_map* map, const void* key, int64_t key_size, int64_t val_size,
                     int32_t kind);
bool velo_map_contains(velo_map* map, const void* key, int64_t key_size, int64_t val_size,
                       int32_t kind);

/* Reference counting (ARC) */
void velo_retain(void* obj);
void velo_release(void* obj);
void* velo_weak_load(void* obj);
void* velo_weak_init(void* obj);
void velo_weak_release(void* obj);

/* Class object header, shared by every class instance. Code generation relies
 * on this fixed layout: meta at offset 0, strong count at 8, weak count at 16,
 * then declared fields. */
typedef struct {
    void* meta;
    int64_t strong;
    int64_t weak;
} velo_object_header;

/* Type checks and traps */
bool velo_class_is(void* meta, int64_t target_id);
void velo_panic_div_zero(void);
void velo_panic_nil_unwrap(void);
void velo_panic_bad_cast(void);
void velo_panic_overflow(void);
void velo_out_of_memory(void);

#endif /* VELO_RT_H */
