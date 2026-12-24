#ifndef VELO_RUNTIME_H
#define VELO_RUNTIME_H

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Object tags used by the internal managed heap representation.  The tag is
 * stored in a hidden header immediately before every managed object. */
enum {
    VELO_OBJ_INT = 1,
    VELO_OBJ_FLOAT = 2,
    VELO_OBJ_BOOL = 3,
    VELO_OBJ_CHAR = 4,
    VELO_OBJ_STRING = 5,
    VELO_OBJ_LIST = 6,
    VELO_OBJ_MAP = 7,
    VELO_OBJ_STRUCT = 8,
    VELO_OBJ_OPTION = 9,
    VELO_OBJ_RESULT = 10,
    VELO_OBJ_ERROR = 11,
    VELO_OBJ_AGGREGATE = 12
};

typedef struct VeloString { char *data; int64_t len; int64_t cap; } VeloString;
typedef struct { void **items; int64_t len; int64_t cap; } VeloList;
typedef struct VeloMapEntry { void *key; void *value; bool used; } VeloMapEntry;
typedef struct { VeloMapEntry *entries; int64_t len; int64_t cap; } VeloMap;
typedef struct { int32_t tag; /* 0=None/Err, 1=Some/Ok */ void *payload; } VeloOption;
typedef struct { int32_t tag; /* 0=Ok,1=Err */ void *payload; } VeloResult;

typedef struct {
    VeloString *code;
    VeloString *message;
} VeloError;

void velo_runtime_init(int argc, char **argv);
void velo_runtime_shutdown(void);

/* managed heap helpers (internal ABI between generated IR and runtime) */
void* velo_alloc(size_t size);
void* velo_alloc_obj(int32_t tag, void* clone_fn, void* equal_fn, size_t size);
void* velo_aggregate_new(int32_t variant, int64_t count);
int32_t velo_aggregate_variant(const void *aggregate);
void* velo_aggregate_get(const void *aggregate, int64_t index);
void velo_aggregate_set(void *aggregate, int64_t index, void *value);
void* velo_value_clone(void* value);
bool velo_value_equal(void* a, void* b);

/* strings (immutable UTF-8 values) */
VeloString* velo_string_from_cstr(const char *s);
VeloString* velo_string_from_bytes(const char *data, int64_t len);
VeloString* velo_string_clone(VeloString* s);
VeloString* velo_string_concat(VeloString* a, VeloString* b);
VeloString* velo_string_from_int(int64_t v);
VeloString* velo_string_from_float(double v);
VeloString* velo_string_from_bool(bool v);
VeloString* velo_string_from_char(int32_t cp);
bool velo_string_eq(VeloString* a, VeloString* b);
VeloString* velo_string_trim(VeloString* s);
int64_t velo_string_length(VeloString* s);
bool velo_string_contains(VeloString* s, VeloString* part);
bool velo_string_starts_with(VeloString* s, VeloString* prefix);
bool velo_string_ends_with(VeloString* s, VeloString* suffix);
VeloList* velo_string_split(VeloString* s, VeloString* sep, int32_t *err);
VeloResult* velo_string_split_result(VeloString* s, VeloString* sep);
VeloResult* velo_string_parse_int(VeloString* s);
VeloResult* velo_string_parse_float(VeloString* s);

/* console/process */
VeloResult* velo_console_write(VeloString* s);
VeloResult* velo_console_write_line(VeloString* s);
VeloResult* velo_console_read_line(void);
VeloList* velo_process_arguments(void);

/* conversions */
double velo_to_float(int64_t v);
VeloResult* velo_to_float_exact(int64_t v);
VeloResult* velo_to_int(double v);

/* collections */
VeloList* velo_list_new(void);
VeloList* velo_list_clone(VeloList *l);
void velo_list_append_inplace(VeloList *l, void *value);
VeloList* velo_list_append(VeloList *l, void *value);
VeloList* velo_list_concat(VeloList *left, VeloList *right);
VeloOption* velo_list_get_option(VeloList *list, int64_t index);
VeloList* velo_list_remove_at(VeloList *l, int64_t index);
int64_t velo_list_length(VeloList *l);
void* velo_list_get(VeloList *l, int64_t index);
void velo_list_set(VeloList *l, int64_t index, void *value);
VeloMap* velo_map_new(void);
VeloMap* velo_map_clone(VeloMap *m);
VeloMap* velo_map_insert(VeloMap *m, void* key, void *value);
VeloMap* velo_map_remove(VeloMap *m, void* key);
bool velo_map_contains_key(VeloMap *m, void* key);
VeloOption* velo_map_get(VeloMap *m, void* key);
int64_t velo_map_length(VeloMap *m);

/* option/result */
VeloOption* velo_option_some(void *value);
VeloOption* velo_option_none(void);
VeloOption* velo_option_clone(VeloOption *o);
bool velo_option_is_some(VeloOption *o);
void* velo_option_unwrap(VeloOption *o);
VeloResult* velo_result_ok(void *value);
VeloResult* velo_result_err(void *value);
VeloResult* velo_result_clone(VeloResult *r);
bool velo_result_is_ok(VeloResult *r);
void* velo_result_unwrap(VeloResult *r);
void* velo_result_unwrap_err(VeloResult *r);
VeloString* velo_error_code(void *err);
VeloString* velo_error_message(void *err);

/* filesystem */
VeloResult* velo_fs_read_text(VeloString* path);
VeloResult* velo_fs_write_text(VeloString* path, VeloString* text);
VeloResult* velo_fs_list_directory(VeloString* path);
VeloResult* velo_fs_create_directory(VeloString* path);

/* testing runner support */
typedef void (*VeloTestFn)(void);
bool velo_test_execute(VeloTestFn fn, const char *name);
const char *velo_test_last_failure(void);
void velo_test_assert_fail(const char *msg, const char *file, int64_t line, int64_t col);

/* math */
int64_t velo_math_abs_int(int64_t v);
double velo_math_abs_float(double v);
int64_t velo_math_min_int(int64_t a, int64_t b);
double velo_math_min_float(double a, double b);
int64_t velo_math_max_int(int64_t a, int64_t b);
double velo_math_max_float(double a, double b);
double velo_math_floor(double v);
double velo_math_ceil(double v);
double velo_math_round(double v);
VeloResult* velo_math_sqrt(double v);

/* runtime errors */
void velo_panic(const char *msg);
void velo_panic_at(const char *msg, const char *file, int64_t line, int64_t col);
void velo_panic_initializer_at(const char *binding, const char *file, int64_t line, int64_t col);
void velo_panic_index(int64_t index, int64_t len);
void velo_panic_index_at(int64_t index, int64_t len, const char *file, int64_t line, int64_t col);
void velo_panic_divzero(void);
void velo_panic_divzero_at(const char *file, int64_t line, int64_t col);
void velo_panic_overflow(const char *op);
void velo_panic_overflow_at(const char *op, const char *file, int64_t line, int64_t col);

/* boxing helpers for primitive values; managed objects (strings, lists, maps,
 * structs, options, results, errors) already carry the object header and are
 * passed directly as `i8*` by generated code. */
void* velo_box_int(int64_t v);
void* velo_box_float(double v);
void* velo_box_bool(bool v);
void* velo_box_char(int32_t v);
void* velo_box_string(VeloString* v);
int64_t velo_unbox_int(void *p);
double velo_unbox_float(void *p);
bool velo_unbox_bool(void *p);
int32_t velo_unbox_char(void *p);
VeloString* velo_unbox_string(void *p);

#ifdef __cplusplus
}
#endif

#endif
