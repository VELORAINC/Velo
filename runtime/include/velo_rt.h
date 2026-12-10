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

#define VELO_RT_ABI_VERSION 2
void velo_rt_abi_v2(void);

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

typedef struct VeloString VeloString;
typedef struct VeloList VeloList;
typedef void VeloObject;

/* Constructors copy bytes. A borrowed view is valid while a handle is retained.
 * List views are read-only and contain elements that can be copied as bytes. */
VeloString* velo_string_handle_new(const char* data, int64_t len);
VeloString* velo_string_handle_retain(VeloString* handle);
void velo_string_handle_release(VeloString* handle);
velo_string velo_string_handle_view(const VeloString* handle);
VeloList* velo_list_handle_new(const void* data, int64_t len, int64_t stride);
VeloList* velo_list_handle_retain(VeloList* handle);
void velo_list_handle_release(VeloList* handle);
velo_list velo_list_handle_view(const VeloList* handle);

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
int32_t velo_string_compare(velo_string a, velo_string b);
int32_t velo_string_next_char(velo_string s, int64_t* cursor);
velo_string velo_string_concat(velo_string a, velo_string b);
velo_string velo_string_new_copy(const char* data, int64_t len);
char* velo_string_to_cstr(velo_string s);
bool velo_string_has_prefix(velo_string s, velo_string prefix);
bool velo_string_has_suffix(velo_string s, velo_string suffix);
bool velo_string_contains(velo_string s, velo_string needle);
int64_t velo_string_index_of(velo_string s, velo_string needle);
velo_string velo_string_uppercase(velo_string s);
velo_string velo_string_lowercase(velo_string s);
velo_string velo_string_trim(velo_string s);
int64_t velo_string_byte_len(velo_string s);
int64_t velo_string_char_count(velo_string s);
int64_t velo_string_display_width(velo_string s);
int64_t velo_string_grapheme_count(velo_string s);
int64_t velo_string_is_valid_utf8(velo_string s);
velo_string velo_string_substring(velo_string s, int64_t start, int64_t len);
velo_string velo_string_replace(velo_string s, velo_string from, velo_string to);
velo_list velo_string_split(velo_string s, velo_string sep);
int64_t velo_string_char_to_byte(velo_string s, int64_t char_index);
int64_t velo_string_byte_to_char(velo_string s, int64_t byte_index);
int64_t velo_string_grapheme_to_byte(velo_string s, int64_t grapheme_index);
int64_t velo_string_byte_to_grapheme(velo_string s, int64_t byte_index);
int64_t velo_string_line_count(velo_string s);
velo_string velo_string_line_at(velo_string s, int64_t line);
int64_t velo_string_is_ascii(velo_string s);
int64_t velo_string_is_rtl(velo_string s);
int64_t velo_string_has_bom(velo_string s);
velo_string velo_string_strip_bom(velo_string s);
velo_string velo_string_normalize_newlines(velo_string s);
int64_t velo_string_intern(velo_string s);
velo_string velo_string_intern_lookup(int64_t id);
int64_t velo_string_intern_count(void);
void* velo_builder_new(void);
void velo_builder_append(void* builder, velo_string text);
velo_string velo_builder_build(void* builder);
void velo_builder_free(void* builder);
int64_t velo_builder_len(void* builder);

/* Byte buffers */
void* velo_bytes_new(int64_t capacity);
void* velo_bytes_from_string(velo_string text);
void* velo_fs_read_bytes(velo_string path);
int64_t velo_bytes_len(void* bytes);
int64_t velo_bytes_get(void* bytes, int64_t index);
void velo_bytes_set(void* bytes, int64_t index, int64_t value);
void velo_bytes_push(void* bytes, int64_t value);
void velo_bytes_append_string(void* bytes, velo_string text);
int64_t velo_bytes_is_valid_utf8(void* bytes);
velo_string velo_bytes_to_string_lossy(void* bytes);
velo_string velo_bytes_to_hex(void* bytes);
void velo_bytes_free(void* bytes);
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
void velo_list_sort(velo_list* list, int32_t kind, int64_t elem_size);
void velo_list_sort_use(void* fn);
void velo_key_eq_use(void* fn);
void velo_list_reverse(velo_list* list);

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

/* Environment, paths, filesystem, and time */
velo_string velo_env_get(velo_string name);
int64_t velo_env_has(velo_string name);
int64_t velo_env_set(velo_string name, velo_string value);
velo_string velo_env_cwd(void);
void velo_env_exit(int64_t code);
velo_string velo_env_home(void);
velo_string velo_env_xdg_config(void);
velo_string velo_env_xdg_data(void);
velo_string velo_env_xdg_cache(void);
velo_list velo_env_args(void);
velo_string velo_path_join(velo_string a, velo_string b);
velo_string velo_path_parent(velo_string path);
velo_string velo_path_name(velo_string path);
velo_string velo_path_extension(velo_string path);
int64_t velo_fs_exists(velo_string path);
int64_t velo_fs_is_dir(velo_string path);
int64_t velo_fs_is_file(velo_string path);
int64_t velo_fs_file_size(velo_string path);
int64_t velo_fs_status(void);
velo_string velo_fs_result(void);
int64_t velo_fs_read_string(velo_string path);
int64_t velo_fs_write_string(velo_string path, velo_string text);
int64_t velo_fs_append_string(velo_string path, velo_string text);
int64_t velo_fs_create_dir(velo_string path);
int64_t velo_fs_create_dir_all(velo_string path);
int64_t velo_fs_remove_file(velo_string path);
int64_t velo_fs_remove_dir_all(velo_string path);
int64_t velo_fs_rename(velo_string from, velo_string to);
velo_list velo_fs_list_dir(velo_string path);
velo_string velo_fs_temp_dir(void);
int64_t velo_time_monotonic_ms(void);
int64_t velo_time_unix_ms(void);
void velo_time_sleep_ms(int64_t ms);
void velo_log(velo_string level, velo_string message);
void velo_panic_message(velo_string message);

/* Processes */
void* velo_process_start(velo_string program, velo_list args, velo_string cwd);
int64_t velo_process_wait(void* handle);
velo_string velo_process_output(void* handle);
int64_t velo_process_kill(void* handle);
void velo_process_free(void* handle);
int64_t velo_ptr_is_null(void* pointer);

/* JSON */
void* velo_json_parse(velo_string text);
velo_string velo_json_error(void);
int64_t velo_json_type(void* node);
int64_t velo_json_int(void* node);
double velo_json_number(void* node);
int64_t velo_json_bool(void* node);
velo_string velo_json_string(void* node);
int64_t velo_json_len(void* node);
void* velo_json_at(void* node, int64_t index);
void* velo_json_get(void* node, velo_string key);
velo_string velo_json_key(void* node, int64_t index);
void velo_json_free(void* node);

/* Reference counting (ARC) */
void velo_retain(VeloObject* obj);
void velo_release(VeloObject* obj);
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
