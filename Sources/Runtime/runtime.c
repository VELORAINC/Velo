#define _POSIX_C_SOURCE 200809L
#include "runtime.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <errno.h>
#include <sys/stat.h>
#include <dirent.h>
#include <unistd.h>
#include <limits.h>
#include <ctype.h>
#include <setjmp.h>

/* ------------------------------------------------------------------ */
/* Internal managed heap                                               */
/* ------------------------------------------------------------------ */

typedef struct VeloObjHeader {
    int32_t tag;
    int32_t reserved;
    void* (*clone_fn)(void*);
    bool (*equal_fn)(void*, void*);
} VeloObjHeader;

static int g_argc = 0;
static char **g_argv = NULL;

static void **g_allocations = NULL;
static size_t g_allocation_count = 0;
static size_t g_allocation_cap = 0;

static jmp_buf g_test_env;
static bool g_test_active = false;
static bool g_test_failed = false;
static char g_test_message[1024];

static bool is_valid_utf8(const char *data, size_t len);

static void oom_fatal(void) {
    fprintf(stderr, "error E1099: out of memory\n");
    exit(1);
}

void* velo_alloc(size_t size) {
    void *p = calloc(1, size ? size : 1);
    if (!p) oom_fatal();
    if (g_allocation_count == g_allocation_cap) {
        size_t nc = g_allocation_cap == 0 ? 256 : g_allocation_cap * 2;
        void **na = (void**)realloc(g_allocations, sizeof(void*) * nc);
        if (!na) oom_fatal();
        g_allocations = na;
        g_allocation_cap = nc;
    }
    g_allocations[g_allocation_count++] = p;
    return p;
}

void* velo_alloc_obj(int32_t tag, void* clone_fn, void* equal_fn, size_t size) {
    size_t total = sizeof(VeloObjHeader) + size;
    char *base = (char*)velo_alloc(total);
    VeloObjHeader *h = (VeloObjHeader*)base;
    h->tag = tag;
    h->reserved = 0;
    h->clone_fn = (void* (*)(void*))clone_fn;
    h->equal_fn = (bool (*)(void*, void*))equal_fn;
    return base + sizeof(VeloObjHeader);
}

typedef struct {
    int32_t variant;
    int64_t count;
    void *items[];
} VeloAggregate;

void* velo_aggregate_new(int32_t variant, int64_t count) {
    if (count < 0 || (uint64_t)count > (SIZE_MAX - sizeof(VeloAggregate)) / sizeof(void*)) oom_fatal();
    VeloAggregate *aggregate = velo_alloc_obj(VELO_OBJ_AGGREGATE, NULL, NULL,
                                             sizeof(VeloAggregate) + (size_t)count * sizeof(void*));
    aggregate->variant = variant;
    aggregate->count = count;
    return aggregate;
}

int32_t velo_aggregate_variant(const void *value) {
    return ((const VeloAggregate*)value)->variant;
}

void* velo_aggregate_get(const void *value, int64_t index) {
    return ((const VeloAggregate*)value)->items[index];
}

void velo_aggregate_set(void *value, int64_t index, void *item) {
    ((VeloAggregate*)value)->items[index] = item;
}

static VeloObjHeader* obj_header(void *p) {
    return ((VeloObjHeader*)p) - 1;
}

void velo_runtime_init(int argc, char **argv) {
    for (int i = 1; i < argc; ++i) {
        if (!is_valid_utf8(argv[i], strlen(argv[i]))) {
            fprintf(stderr, "error E1001: invalid UTF-8 in process argument\n");
            exit(1);
        }
    }
    g_argc = argc;
    g_argv = argv;
}

void velo_runtime_shutdown(void) {
    for (size_t i = 0; i < g_allocation_count; i++) {
        free(g_allocations[i]);
    }
    free(g_allocations);
    g_allocations = NULL;
    g_allocation_count = 0;
    g_allocation_cap = 0;
}

/* ------------------------------------------------------------------ */
/* Fatal runtime diagnostics                                           */
/* ------------------------------------------------------------------ */

static void fatal_at(const char *code, const char *msg, const char *file, int64_t line, int64_t col) {
    if (file && file[0]) {
        fprintf(stderr, "%s:%lld:%lld: error %s: %s\n", file, (long long)line, (long long)col, code, msg);
    } else {
        fprintf(stderr, "error %s: %s\n", code, msg);
    }
    exit(1);
}

void velo_panic(const char *msg) {
    fatal_at("E1005", msg ? msg : "runtime panic", NULL, 0, 0);
}
void velo_panic_at(const char *msg, const char *file, int64_t line, int64_t col) {
    fatal_at("E1005", msg ? msg : "runtime panic", file, line, col);
}
void velo_panic_initializer_at(const char *binding, const char *file, int64_t line, int64_t col) {
    char message[256];
    snprintf(message, sizeof(message), "Cyclic or premature access to global initializer '%s'", binding);
    fatal_at("E1010", message, file, line, col);
}
void velo_panic_index_at(int64_t index, int64_t len, const char *file, int64_t line, int64_t col) {
    char buf[128];
    snprintf(buf, sizeof(buf), "list index out of range: index %lld, length %lld", (long long)index, (long long)len);
    fatal_at("E1002", buf, file, line, col);
}
void velo_panic_index(int64_t index, int64_t len) {
    velo_panic_index_at(index, len, NULL, 0, 0);
}
void velo_panic_divzero_at(const char *file, int64_t line, int64_t col) {
    fatal_at("E1003", "integer division by zero", file, line, col);
}
void velo_panic_divzero(void) { velo_panic_divzero_at(NULL, 0, 0); }
void velo_panic_overflow_at(const char *op, const char *file, int64_t line, int64_t col) {
    char buf[128];
    snprintf(buf, sizeof(buf), "integer overflow in %s", op ? op : "operation");
    fatal_at("E1004", buf, file, line, col);
}
void velo_panic_overflow(const char *op) { velo_panic_overflow_at(op, NULL, 0, 0); }

/* ------------------------------------------------------------------ */
/* Strings (immutable UTF-8)                                           */
/* ------------------------------------------------------------------ */

VeloString* velo_string_from_bytes(const char *buf, int64_t len) {
    size_t n = len < 0 ? 0 : (size_t)len;
    VeloString *r = (VeloString*)velo_alloc_obj(VELO_OBJ_STRING, NULL, NULL, sizeof(VeloString));
    r->data = (char*)velo_alloc(n + 1);
    if (n) memcpy(r->data, buf, n);
    r->data[n] = '\0';
    r->len = (int64_t)n;
    r->cap = (int64_t)n + 1;
    return r;
}

VeloString* velo_string_from_cstr(const char *s) {
    if (!s) s = "";
    return velo_string_from_bytes(s, strlen(s));
}

VeloString* velo_string_clone(VeloString* s) {
    /* Strings are immutable, so sharing the managed value is a valid copy. */
    return s;
}

VeloString* velo_string_concat(VeloString* a, VeloString* b) {
    size_t an = a ? (size_t)a->len : 0;
    size_t bn = b ? (size_t)b->len : 0;
    size_t n = an + bn;
    char *buf = (char*)velo_alloc(n + 1);
    if (an) memcpy(buf, a->data, an);
    if (bn) memcpy(buf + an, b->data, bn);
    buf[n] = '\0';
    VeloString *r = (VeloString*)velo_alloc_obj(VELO_OBJ_STRING, NULL, NULL, sizeof(VeloString));
    r->data = buf; r->len = (int64_t)n; r->cap = (int64_t)n + 1;
    return r;
}

VeloString* velo_string_from_int(int64_t v) {
    char buf[64];
    snprintf(buf, sizeof(buf), "%lld", (long long)v);
    return velo_string_from_cstr(buf);
}

VeloString* velo_string_from_float(double v) {
    char buf[128];
    if (isnan(v)) return velo_string_from_cstr("NaN");
    if (isinf(v)) return velo_string_from_cstr(v < 0 ? "-Infinity" : "Infinity");
    snprintf(buf, sizeof(buf), "%.17g", v);
    return velo_string_from_cstr(buf);
}

VeloString* velo_string_from_bool(bool v) { return velo_string_from_cstr(v ? "True" : "False"); }

static int utf8_encode(uint32_t cp, char out[4]) {
    if (cp <= 0x7F) { out[0] = (char)cp; return 1; }
    if (cp <= 0x7FF) {
        out[0] = (char)(0xC0 | ((cp >> 6) & 0x1F));
        out[1] = (char)(0x80 | (cp & 0x3F));
        return 2;
    }
    if (cp <= 0xFFFF) {
        out[0] = (char)(0xE0 | ((cp >> 12) & 0x0F));
        out[1] = (char)(0x80 | ((cp >> 6) & 0x3F));
        out[2] = (char)(0x80 | (cp & 0x3F));
        return 3;
    }
    out[0] = (char)(0xF0 | ((cp >> 18) & 0x07));
    out[1] = (char)(0x80 | ((cp >> 12) & 0x3F));
    out[2] = (char)(0x80 | ((cp >> 6) & 0x3F));
    out[3] = (char)(0x80 | (cp & 0x3F));
    return 4;
}

VeloString* velo_string_from_char(int32_t cp) {
    char buf[4];
    int n = utf8_encode((uint32_t)cp, buf);
    return velo_string_from_bytes(buf, (size_t)n);
}

bool velo_string_eq(VeloString* a, VeloString* b) {
    if (a == b) return true;
    if (!a || !b) return false;
    if (a->len != b->len) return false;
    if (a->len == 0) return true;
    return memcmp(a->data, b->data, (size_t)a->len) == 0;
}

/* UTF-8 helpers */
static int utf8_decode(const char *s, size_t len, size_t pos, uint32_t *out) {
    unsigned char b = (unsigned char)s[pos];
    size_t n; uint32_t cp;
    if ((b & 0x80) == 0) { n = 1; cp = b; }
    else if ((b & 0xE0) == 0xC0) { n = 2; cp = b & 0x1F; }
    else if ((b & 0xF0) == 0xE0) { n = 3; cp = b & 0x0F; }
    else if ((b & 0xF8) == 0xF0) { n = 4; cp = b & 0x07; }
    else { *out = 0xFFFD; return 1; }
    if (pos + n > len) { *out = 0xFFFD; return 1; }
    for (size_t i = 1; i < n; i++) {
        unsigned char c = (unsigned char)s[pos + i];
        if ((c & 0xC0) != 0x80) { *out = 0xFFFD; return 1; }
        cp = (cp << 6) | (c & 0x3F);
    }
    *out = cp;
    return (int)n;
}

static bool is_valid_utf8(const char *data, size_t len) {
    size_t i = 0;
    while (i < len) {
        unsigned char b = (unsigned char)data[i];
        size_t n; uint32_t minv;
        if (b <= 0x7F) { n = 1; minv = 0; }
        else if ((b & 0xE0) == 0xC0) { n = 2; minv = 0x80; }
        else if ((b & 0xF0) == 0xE0) { n = 3; minv = 0x800; }
        else if ((b & 0xF8) == 0xF0) { n = 4; minv = 0x10000; }
        else return false;
        if (i + n > len) return false;
        uint32_t cp = b & (n == 1 ? 0x7F : n == 2 ? 0x1F : n == 3 ? 0x0F : 0x07);
        for (size_t k = 1; k < n; k++) {
            unsigned char c = (unsigned char)data[i + k];
            if ((c & 0xC0) != 0x80) return false;
            cp = (cp << 6) | (c & 0x3F);
        }
        if (cp < minv) return false;
        if (cp > 0x10FFFF) return false;
        if (cp >= 0xD800 && cp <= 0xDFFF) return false;
        i += n;
    }
    return true;
}

static int64_t utf8_count(const char *s, size_t len) {
    int64_t count = 0;
    size_t i = 0;
    while (i < len) { uint32_t cp; i += (size_t)utf8_decode(s, len, i, &cp); count++; }
    return count;
}

static bool is_unicode_space(uint32_t cp) {
    if (cp == 0x20 || cp == 0x09 || cp == 0x0A || cp == 0x0B || cp == 0x0C || cp == 0x0D) return true;
    if (cp == 0x85 || cp == 0xA0 || cp == 0x1680) return true;
    if (cp >= 0x2000 && cp <= 0x200A) return true;
    if (cp == 0x2028 || cp == 0x2029 || cp == 0x202F || cp == 0x205F || cp == 0x3000) return true;
    return false;
}

VeloString* velo_string_trim(VeloString* s) {
    if (!s || s->len == 0) return velo_string_from_cstr("");
    size_t i = 0;
    size_t len = (size_t)s->len;
    while (i < len) {
        uint32_t cp; int n = utf8_decode(s->data, len, i, &cp);
        if (!is_unicode_space(cp)) break;
        i += (size_t)n;
    }
    size_t j = len;
    while (j > i) {
        size_t k = j - 1;
        while (k > i && (((unsigned char)s->data[k] & 0xC0) == 0x80)) k--;
        uint32_t cp; utf8_decode(s->data, len, k, &cp);
        if (!is_unicode_space(cp)) break;
        j = k;
    }
    return velo_string_from_bytes(s->data + i, j - i);
}

int64_t velo_string_length(VeloString* s) { return s ? utf8_count(s->data, (size_t)s->len) : 0; }

bool velo_string_contains(VeloString* s, VeloString* part) {
    if (!s || !part) return false;
    if (part->len == 0) return true;
    if (part->len > s->len) return false;
    for (size_t i = 0; i + (size_t)part->len <= (size_t)s->len; i++) {
        if (memcmp(s->data + i, part->data, (size_t)part->len) == 0) return true;
    }
    return false;
}
bool velo_string_starts_with(VeloString* s, VeloString* prefix) {
    if (!s || !prefix) return false;
    if (prefix->len > s->len) return false;
    return memcmp(s->data, prefix->data, (size_t)prefix->len) == 0;
}
bool velo_string_ends_with(VeloString* s, VeloString* suffix) {
    if (!s || !suffix) return false;
    if (suffix->len > s->len) return false;
    return memcmp(s->data + (s->len - suffix->len), suffix->data, (size_t)suffix->len) == 0;
}

/* ------------------------------------------------------------------ */
/* Generic cloning and equality                                        */
/* ------------------------------------------------------------------ */

static bool error_equal(void *a, void *b);

void* velo_value_clone(void* value) {
    if (!value) return NULL;
    VeloObjHeader *h = obj_header(value);
    if (h->clone_fn) return h->clone_fn(value);
    switch (h->tag) {
        case VELO_OBJ_INT: {
            void *r = velo_alloc_obj(VELO_OBJ_INT, NULL, NULL, sizeof(int64_t));
            memcpy(r, value, sizeof(int64_t));
            return r;
        }
        case VELO_OBJ_FLOAT: {
            void *r = velo_alloc_obj(VELO_OBJ_FLOAT, NULL, NULL, sizeof(double));
            memcpy(r, value, sizeof(double));
            return r;
        }
        case VELO_OBJ_BOOL: {
            void *r = velo_alloc_obj(VELO_OBJ_BOOL, NULL, NULL, sizeof(bool));
            memcpy(r, value, sizeof(bool));
            return r;
        }
        case VELO_OBJ_CHAR: {
            void *r = velo_alloc_obj(VELO_OBJ_CHAR, NULL, NULL, sizeof(int32_t));
            memcpy(r, value, sizeof(int32_t));
            return r;
        }
        case VELO_OBJ_STRING:
            return value; /* immutable */
        case VELO_OBJ_LIST:
            return velo_list_clone((VeloList*)value);
        case VELO_OBJ_MAP:
            return velo_map_clone((VeloMap*)value);
        case VELO_OBJ_OPTION:
            return velo_option_clone((VeloOption*)value);
        case VELO_OBJ_RESULT:
            return velo_result_clone((VeloResult*)value);
        case VELO_OBJ_AGGREGATE: {
            VeloAggregate *source = value;
            VeloAggregate *copy = velo_aggregate_new(source->variant, source->count);
            for (int64_t i = 0; i < source->count; ++i) copy->items[i] = velo_value_clone(source->items[i]);
            return copy;
        }
        case VELO_OBJ_ERROR: {
            VeloError *src = (VeloError*)value;
            VeloError *dst = (VeloError*)velo_alloc_obj(VELO_OBJ_ERROR, NULL, error_equal, sizeof(VeloError));
            dst->code = src->code;
            dst->message = src->message;
            return dst;
        }
        default:
            return value;
    }
}

bool velo_value_equal(void* a, void* b) {
    if (a == b) return true;
    if (!a || !b) return false;
    VeloObjHeader *ha = obj_header(a);
    VeloObjHeader *hb = obj_header(b);
    if (ha->tag != hb->tag) return false;
    if (ha->equal_fn && hb->equal_fn) return ha->equal_fn(a, b);
    if (ha->equal_fn) return ha->equal_fn(a, b);
    if (hb->equal_fn) return hb->equal_fn(a, b);
    switch (ha->tag) {
        case VELO_OBJ_INT: return *(int64_t*)a == *(int64_t*)b;
        case VELO_OBJ_FLOAT: {
            double x = *(double*)a, y = *(double*)b;
            return x == y; /* NaN != NaN */
        }
        case VELO_OBJ_BOOL: return *(bool*)a == *(bool*)b;
        case VELO_OBJ_CHAR: return *(int32_t*)a == *(int32_t*)b;
        case VELO_OBJ_STRING: return velo_string_eq((VeloString*)a, (VeloString*)b);
        case VELO_OBJ_LIST: {
            VeloList *x = (VeloList*)a, *y = (VeloList*)b;
            if (x->len != y->len) return false;
            for (int64_t i = 0; i < x->len; i++) {
                if (!velo_value_equal(x->items[i], y->items[i])) return false;
            }
            return true;
        }
        case VELO_OBJ_MAP: {
            VeloMap *x = (VeloMap*)a, *y = (VeloMap*)b;
            if (x->len != y->len) return false;
            for (int64_t i = 0; i < x->cap; i++) {
                if (!x->entries[i].used) continue;
                int64_t found = -1;
                for (int64_t j = 0; j < y->cap; j++) {
                    if (y->entries[j].used && velo_value_equal(x->entries[i].key, y->entries[j].key)) {
                        found = j; break;
                    }
                }
                if (found < 0) return false;
                if (!velo_value_equal(x->entries[i].value, y->entries[found].value)) return false;
            }
            return true;
        }
        case VELO_OBJ_OPTION: {
            VeloOption *x = (VeloOption*)a, *y = (VeloOption*)b;
            if (x->tag != y->tag) return false;
            if (x->tag == 0) return true;
            return velo_value_equal(x->payload, y->payload);
        }
        case VELO_OBJ_RESULT: {
            VeloResult *x = (VeloResult*)a, *y = (VeloResult*)b;
            if (x->tag != y->tag) return false;
            return velo_value_equal(x->payload, y->payload);
        }
        case VELO_OBJ_AGGREGATE: {
            VeloAggregate *x = a, *y = b;
            if (x->variant != y->variant || x->count != y->count) return false;
            for (int64_t i = 0; i < x->count; ++i) {
                if (!velo_value_equal(x->items[i], y->items[i])) return false;
            }
            return true;
        }
        case VELO_OBJ_ERROR:
            return error_equal(a, b);
        default:
            return false;
    }
}

static bool error_equal(void *a, void *b) {
    VeloError *x = (VeloError*)a, *y = (VeloError*)b;
    return velo_string_eq(x->code, y->code) && velo_string_eq(x->message, y->message);
}

/* ------------------------------------------------------------------ */
/* Boxing helpers for primitive values                                 */
/* ------------------------------------------------------------------ */

void* velo_box_int(int64_t v) {
    int64_t *p = (int64_t*)velo_alloc_obj(VELO_OBJ_INT, NULL, NULL, sizeof(int64_t));
    *p = v;
    return p;
}
void* velo_box_float(double v) {
    double *p = (double*)velo_alloc_obj(VELO_OBJ_FLOAT, NULL, NULL, sizeof(double));
    *p = v;
    return p;
}
void* velo_box_bool(bool v) {
    bool *p = (bool*)velo_alloc_obj(VELO_OBJ_BOOL, NULL, NULL, sizeof(bool));
    *p = v;
    return p;
}
void* velo_box_char(int32_t v) {
    int32_t *p = (int32_t*)velo_alloc_obj(VELO_OBJ_CHAR, NULL, NULL, sizeof(int32_t));
    *p = v;
    return p;
}
void* velo_box_string(VeloString* v) { return (void*)v; }
int64_t velo_unbox_int(void *p) { return p ? *(int64_t*)p : 0; }
double velo_unbox_float(void *p) { return p ? *(double*)p : 0.0; }
bool velo_unbox_bool(void *p) { return p ? *(bool*)p : false; }
int32_t velo_unbox_char(void *p) { return p ? *(int32_t*)p : 0; }
VeloString* velo_unbox_string(void *p) { return p ? (VeloString*)p : velo_string_from_cstr(""); }

/* ------------------------------------------------------------------ */
/* Lists                                                               */
/* ------------------------------------------------------------------ */

VeloList* velo_list_new(void) {
    VeloList *l = (VeloList*)velo_alloc_obj(VELO_OBJ_LIST, NULL, NULL, sizeof(VeloList));
    l->cap = 0; l->len = 0; l->items = NULL;
    return l;
}

VeloList* velo_list_clone(VeloList *l) {
    VeloList *n = velo_list_new();
    if (!l) return n;
    n->len = l->len;
    n->cap = l->len;
    if (n->cap > 0) {
        n->items = (void**)velo_alloc(sizeof(void*) * (size_t)n->cap);
        for (int64_t i = 0; i < l->len; i++) {
            n->items[i] = velo_value_clone(l->items[i]);
        }
    }
    return n;
}

void velo_list_append_inplace(VeloList *l, void *value) {
    if (l->len >= l->cap) {
        int64_t nc = l->cap == 0 ? 4 : l->cap * 2;
        void **ni = (void**)velo_alloc(sizeof(void*) * (size_t)nc);
        if (l->items && l->len > 0) memcpy(ni, l->items, sizeof(void*) * (size_t)l->len);
        l->items = ni; l->cap = nc;
    }
    l->items[l->len++] = value;
}

VeloList* velo_list_append(VeloList *l, void *value) {
    VeloList *n = velo_list_clone(l);
    velo_list_append_inplace(n, velo_value_clone(value));
    return n;
}

VeloList* velo_list_concat(VeloList *left, VeloList *right) {
    VeloList *out = velo_list_clone(left);
    for (int64_t i = 0; i < right->len; ++i) {
        velo_list_append_inplace(out, velo_value_clone(right->items[i]));
    }
    return out;
}

VeloOption* velo_list_get_option(VeloList *list, int64_t index) {
    if (index < 0 || index >= list->len) return velo_option_none();
    return velo_option_some(velo_value_clone(list->items[index]));
}

VeloList* velo_list_remove_at(VeloList *l, int64_t index) {
    if (!l || index < 0 || index >= l->len) velo_panic_index(index, l ? l->len : 0);
    VeloList *n = velo_list_new();
    n->len = l->len - 1;
    n->cap = n->len;
    if (n->cap > 0) {
        n->items = (void**)velo_alloc(sizeof(void*) * (size_t)n->cap);
        int64_t j = 0;
        for (int64_t i = 0; i < l->len; i++) {
            if (i == index) continue;
            n->items[j++] = velo_value_clone(l->items[i]);
        }
    }
    return n;
}

int64_t velo_list_length(VeloList *l) { return l ? l->len : 0; }

void* velo_list_get(VeloList *l, int64_t index) {
    if (!l || index < 0 || index >= l->len) velo_panic_index(index, l ? l->len : 0);
    return l->items[index];
}

void velo_list_set(VeloList *l, int64_t index, void *value) {
    if (!l || index < 0 || index >= l->len) velo_panic_index(index, l ? l->len : 0);
    l->items[index] = velo_value_clone(value);
}

/* ------------------------------------------------------------------ */
/* Maps                                                                */
/* ------------------------------------------------------------------ */

VeloMap* velo_map_new(void) {
    VeloMap *m = (VeloMap*)velo_alloc_obj(VELO_OBJ_MAP, NULL, NULL, sizeof(VeloMap));
    m->entries = NULL; m->len = 0; m->cap = 0;
    return m;
}

VeloMap* velo_map_clone(VeloMap *m) {
    VeloMap *n = velo_map_new();
    if (!m) return n;
    n->len = m->len;
    n->cap = m->cap;
    if (n->cap > 0) {
        n->entries = (VeloMapEntry*)velo_alloc(sizeof(VeloMapEntry) * (size_t)n->cap);
        for (int64_t i = 0; i < m->cap; i++) {
            if (m->entries[i].used) {
                n->entries[i].used = true;
                n->entries[i].key = velo_value_clone(m->entries[i].key);
                n->entries[i].value = velo_value_clone(m->entries[i].value);
            }
        }
    }
    return n;
}

static int64_t map_find(VeloMap *m, void *key) {
    if (!m || !key) return -1;
    for (int64_t i = 0; i < m->cap; i++) {
        if (m->entries[i].used && velo_value_equal(m->entries[i].key, key)) return i;
    }
    return -1;
}

VeloMap* velo_map_insert(VeloMap *m, void* key, void *value) {
    VeloMap *n = velo_map_clone(m);
    int64_t idx = map_find(n, key);
    if (idx >= 0) {
        n->entries[idx].value = velo_value_clone(value);
        return n;
    }
    for (int64_t i = 0; i < n->cap; i++) {
        if (!n->entries[i].used) {
            n->entries[i].used = true;
            n->entries[i].key = velo_value_clone(key);
            n->entries[i].value = velo_value_clone(value);
            n->len++;
            return n;
        }
    }
    int64_t oldCap = n->cap;
    int64_t nc = n->cap == 0 ? 4 : n->cap * 2;
    VeloMapEntry *ne = (VeloMapEntry*)velo_alloc(sizeof(VeloMapEntry) * (size_t)nc);
    if (n->entries && n->cap > 0) memcpy(ne, n->entries, sizeof(VeloMapEntry) * (size_t)n->cap);
    n->entries = ne;
    n->cap = nc;
    n->entries[oldCap].used = true;
    n->entries[oldCap].key = velo_value_clone(key);
    n->entries[oldCap].value = velo_value_clone(value);
    n->len++;
    return n;
}

VeloMap* velo_map_remove(VeloMap *m, void* key) {
    VeloMap *n = velo_map_clone(m);
    int64_t idx = map_find(n, key);
    if (idx >= 0) {
        n->entries[idx].used = false;
        n->entries[idx].key = NULL;
        n->entries[idx].value = NULL;
        n->len--;
    }
    return n;
}

bool velo_map_contains_key(VeloMap *m, void* key) { return map_find(m, key) >= 0; }

VeloOption* velo_map_get(VeloMap *m, void* key) {
    int64_t idx = map_find(m, key);
    if (idx < 0) return velo_option_none();
    return velo_option_some(velo_value_clone(m->entries[idx].value));
}

int64_t velo_map_length(VeloMap *m) { return m ? m->len : 0; }

/* ------------------------------------------------------------------ */
/* Option / Result                                                     */
/* ------------------------------------------------------------------ */

VeloOption* velo_option_some(void *value) {
    VeloOption *o = (VeloOption*)velo_alloc_obj(VELO_OBJ_OPTION, NULL, NULL, sizeof(VeloOption));
    o->tag = 1; o->payload = value;
    return o;
}
VeloOption* velo_option_none(void) {
    VeloOption *o = (VeloOption*)velo_alloc_obj(VELO_OBJ_OPTION, NULL, NULL, sizeof(VeloOption));
    o->tag = 0; o->payload = NULL;
    return o;
}
VeloOption* velo_option_clone(VeloOption *o) {
    if (!o || o->tag != 1) return velo_option_none();
    return velo_option_some(velo_value_clone(o->payload));
}
bool velo_option_is_some(VeloOption *o) { return o && o->tag == 1; }
void* velo_option_unwrap(VeloOption *o) {
    if (!o || o->tag != 1) velo_panic("unwrap on None");
    return o->payload;
}

static VeloResult* make_error_result(const char *code, const char *msg) {
    VeloError *e = (VeloError*)velo_alloc_obj(VELO_OBJ_ERROR, NULL, error_equal, sizeof(VeloError));
    e->code = velo_string_from_cstr(code);
    e->message = velo_string_from_cstr(msg);
    return velo_result_err(e);
}

static VeloResult* velo_result_make(int32_t tag, void *value) {
    VeloResult *r = (VeloResult*)velo_alloc_obj(VELO_OBJ_RESULT, NULL, NULL, sizeof(VeloResult));
    r->tag = tag; r->payload = value;
    return r;
}
VeloResult* velo_result_ok(void *value) { return velo_result_make(0, value); }
VeloResult* velo_result_err(void *value) { return velo_result_make(1, value); }
VeloResult* velo_result_clone(VeloResult *r) {
    if (!r) return velo_result_ok(NULL);
    return velo_result_make(r->tag, velo_value_clone(r->payload));
}
bool velo_result_is_ok(VeloResult *r) { return r && r->tag == 0; }
void* velo_result_unwrap(VeloResult *r) {
    if (!r || r->tag != 0) velo_panic("unwrap on Err");
    return r->payload;
}
void* velo_result_unwrap_err(VeloResult *r) {
    if (!r || r->tag != 1) velo_panic("unwrap_err on Ok");
    return r->payload;
}
VeloString* velo_error_code(void *err) {
    if (!err) return velo_string_from_cstr("");
    return ((VeloError*)err)->code;
}
VeloString* velo_error_message(void *err) {
    if (!err) return velo_string_from_cstr("");
    return ((VeloError*)err)->message;
}

/* ------------------------------------------------------------------ */
/* Console / process                                                   */
/* ------------------------------------------------------------------ */

VeloResult* velo_console_write(VeloString* s) {
    if (!s) s = velo_string_from_cstr("");
    size_t n = fwrite(s->data, 1, (size_t)s->len, stdout);
    if (n != (size_t)s->len) return make_error_result("IOFailure", "Failed to write to stdout");
    if (fflush(stdout) != 0) return make_error_result("IOFailure", "Failed to flush stdout");
    return velo_result_ok(NULL);
}

VeloResult* velo_console_write_line(VeloString* s) {
    if (!s) s = velo_string_from_cstr("");
    size_t n = fwrite(s->data, 1, (size_t)s->len, stdout);
    if (n != (size_t)s->len) return make_error_result("IOFailure", "Failed to write to stdout");
    if (fputc('\n', stdout) == EOF) return make_error_result("IOFailure", "Failed to write to stdout");
    if (fflush(stdout) != 0) return make_error_result("IOFailure", "Failed to flush stdout");
    return velo_result_ok(NULL);
}

VeloResult* velo_console_read_line(void) {
    char *buf = NULL; size_t cap = 0; size_t len = 0; int c = EOF;
    while ((c = fgetc(stdin)) != EOF) {
        if (len + 1 >= cap) {
            size_t nc = cap == 0 ? 128 : cap * 2;
            char *nb = (char*)realloc(buf, nc);
            if (!nb) { free(buf); return make_error_result("IOFailure", "Out of memory"); }
            buf = nb; cap = nc;
        }
        buf[len++] = (char)c;
        if (c == '\n') break;
    }
    if (ferror(stdin)) {
        free(buf);
        return make_error_result("IOFailure", "Failed to read from stdin");
    }
    if (c == EOF && len == 0) {
        free(buf);
        return velo_result_ok(velo_option_none());
    }
    size_t outLen = len;
    if (outLen > 0 && buf[outLen - 1] == '\n') {
        outLen--;
        if (outLen > 0 && buf[outLen - 1] == '\r') outLen--;
    } else if (outLen > 0 && buf[outLen - 1] == '\r') {
        outLen--;
    }
    if (!is_valid_utf8(buf, outLen)) {
        free(buf);
        return make_error_result("InvalidEncoding", "Input is not valid UTF-8");
    }
    VeloString *s = velo_string_from_bytes(buf ? buf : "", outLen);
    free(buf);
    return velo_result_ok(velo_option_some((void*)s));
}

VeloList* velo_process_arguments(void) {
    VeloList *l = velo_list_new();
    for (int i = 1; i < g_argc; i++) {
        velo_list_append_inplace(l, (void*)velo_string_from_cstr(g_argv[i]));
    }
    return l;
}

/* ------------------------------------------------------------------ */
/* Conversions                                                         */
/* ------------------------------------------------------------------ */

double velo_to_float(int64_t v) { return (double)v; }

VeloResult* velo_to_float_exact(int64_t v) {
    double converted = velo_to_float(v);
    if (converted >= 0x1p63 || (int64_t)converted != v) {
        return make_error_result("PrecisionLoss", "Integer cannot be represented exactly as Float");
    }
    return velo_result_ok(velo_box_float(converted));
}

VeloResult* velo_to_int(double v) {
    if (isnan(v) || isinf(v)) return make_error_result("NonFinite", "Value is not finite");
    if (v >= 9223372036854775808.0 || v < -9223372036854775808.0)
        return make_error_result("OutOfRange", "Value is out of Int range");
    int64_t r = (int64_t)v; /* truncates toward zero */
    return velo_result_ok(velo_box_int(r));
}

/* ------------------------------------------------------------------ */
/* String split / parse                                                */
/* ------------------------------------------------------------------ */

VeloList* velo_string_split(VeloString* s, VeloString* sep, int32_t *err) {
    VeloList *out = velo_list_new();
    if (!sep || sep->len == 0) { if (err) *err = 1; return out; }
    if (!s) s = velo_string_from_cstr("");
    size_t i = 0, last = 0;
    while (i + (size_t)sep->len <= (size_t)s->len) {
        if (memcmp(s->data + i, sep->data, (size_t)sep->len) == 0) {
            velo_list_append_inplace(out, (void*)velo_string_from_bytes(s->data + last, i - last));
            i += (size_t)sep->len;
            last = i;
        } else {
            i++;
        }
    }
    velo_list_append_inplace(out, (void*)velo_string_from_bytes(s->data + last, (size_t)s->len - last));
    if (err) *err = 0;
    return out;
}

VeloResult* velo_string_split_result(VeloString* s, VeloString* sep) {
    if (!sep || sep->len == 0) {
        VeloError *e = (VeloError*)velo_alloc_obj(VELO_OBJ_ERROR, NULL, error_equal, sizeof(VeloError));
        e->code = velo_string_from_cstr("EmptySeparator");
        e->message = velo_string_from_cstr("Separator must not be empty");
        return velo_result_err(e);
    }
    int32_t err = 0;
    VeloList *out = velo_string_split(s, sep, &err);
    if (err != 0) {
        VeloError *e = (VeloError*)velo_alloc_obj(VELO_OBJ_ERROR, NULL, error_equal, sizeof(VeloError));
        e->code = velo_string_from_cstr("EmptySeparator");
        e->message = velo_string_from_cstr("Separator must not be empty");
        return velo_result_err(e);
    }
    return velo_result_ok((void*)out);
}

VeloResult* velo_string_parse_int(VeloString* s) {
    size_t len = s ? (size_t)s->len : 0;
    if (len == 0) return make_error_result("InvalidNumber", "Invalid integer");
    size_t i = 0; bool neg = false;
    if (s->data[i] == '+' || s->data[i] == '-') {
        neg = s->data[i] == '-';
        i++;
        if (i >= len) return make_error_result("InvalidNumber", "Invalid integer");
    }
    uint64_t val = 0;
    const uint64_t limit = (uint64_t)INT64_MAX + neg;
    bool overflow = false;
    for (; i < len; i++) {
        char c = s->data[i];
        if (c < '0' || c > '9') return make_error_result("InvalidNumber", "Invalid integer");
        unsigned digit = (unsigned)(c - '0');
        if (val > (limit - digit) / 10) overflow = true;
        if (!overflow) val = val * 10 + digit;
    }
    if (overflow) return make_error_result("OutOfRange", "Integer out of range");
    if (neg) {
        if (val == limit)
            return velo_result_ok(velo_box_int(INT64_MIN));
        return velo_result_ok(velo_box_int(-(int64_t)val));
    }
    return velo_result_ok(velo_box_int((int64_t)val));
}

VeloResult* velo_string_parse_float(VeloString* s) {
    size_t len = s ? (size_t)s->len : 0;
    if (len == 0) return make_error_result("InvalidNumber", "Invalid float");
    /* Validate decimal syntax: [+-]? (digits [ . digits? ] | . digits) ([eE][+-]?digits)? */
    size_t i = 0;
    if (s->data[i] == '+' || s->data[i] == '-') i++;
    size_t intDigits = 0, fracDigits = 0;
    while (i < len && s->data[i] >= '0' && s->data[i] <= '9') { i++; intDigits++; }
    if (i < len && s->data[i] == '.') {
        i++;
        while (i < len && s->data[i] >= '0' && s->data[i] <= '9') { i++; fracDigits++; }
    }
    if (intDigits == 0 && fracDigits == 0)
        return make_error_result("InvalidNumber", "Invalid float");
    if (i < len && (s->data[i] == 'e' || s->data[i] == 'E')) {
        i++;
        if (i < len && (s->data[i] == '+' || s->data[i] == '-')) i++;
        size_t expDigits = 0;
        while (i < len && s->data[i] >= '0' && s->data[i] <= '9') { i++; expDigits++; }
        if (expDigits == 0) return make_error_result("InvalidNumber", "Invalid float");
    }
    if (i != len) return make_error_result("InvalidNumber", "Invalid float");

    char *tmp = (char*)malloc(len + 1);
    if (!tmp) return make_error_result("IOFailure", "Out of memory");
    memcpy(tmp, s->data, len);
    tmp[len] = '\0';
    char *end = NULL;
    errno = 0;
    double v = strtod(tmp, &end);
    bool underflow = errno == ERANGE && v == 0.0;
    bool consumedAll = (end == tmp + len);
    free(tmp);
    if (!consumedAll) return make_error_result("InvalidNumber", "Invalid float");
    if (!isfinite(v) || underflow) return make_error_result("OutOfRange", "Float out of range");
    return velo_result_ok(velo_box_float(v));
}

/* ------------------------------------------------------------------ */
/* Filesystem                                                          */
/* ------------------------------------------------------------------ */

static const char* io_error_code(int e) {
    switch (e) {
        case ENOENT: return "NotFound";
        case EACCES: case EPERM: return "PermissionDenied";
        case EEXIST: return "AlreadyExists";
        case ENOTDIR: return "NotDirectory";
        case EISDIR: return "IsDirectory";
        case EINVAL: case ENAMETOOLONG: return "InvalidPath";
        default: return "IOFailure";
    }
}

static VeloResult* io_error(int e) {
    return make_error_result(io_error_code(e), strerror(e));
}

static bool valid_path(const VeloString *path) {
    return path && path->len > 0 && !memchr(path->data, '\0', (size_t)path->len);
}

static char* path_to_cstr(VeloString *path) {
    size_t len = path ? (size_t)path->len : 0;
    char *p = (char*)malloc(len + 1);
    if (!p) return NULL;
    if (len) memcpy(p, path->data, len);
    p[len] = '\0';
    return p;
}

VeloResult* velo_fs_read_text(VeloString* path) {
    if (!valid_path(path)) return io_error(EINVAL);
    char *p = path_to_cstr(path);
    if (!p) return make_error_result("IOFailure", "Out of memory");
    FILE *f = fopen(p, "rb");
    if (!f) { int e = errno; free(p); return io_error(e); }
    struct stat st;
    if (fstat(fileno(f), &st) == 0 && S_ISDIR(st.st_mode)) { fclose(f); free(p); return make_error_result("IsDirectory", "Path is a directory"); }
    size_t cap = 4096, len = 0;
    char *buf = (char*)malloc(cap);
    if (!buf) { fclose(f); free(p); return make_error_result("IOFailure", "Out of memory"); }
    for (;;) {
        if (len + 4096 + 1 > cap) {
            cap *= 2;
            char *nb = (char*)realloc(buf, cap);
            if (!nb) { free(buf); fclose(f); free(p); return make_error_result("IOFailure", "Out of memory"); }
            buf = nb;
        }
        size_t n = fread(buf + len, 1, 4096, f);
        len += n;
        if (n < 4096) {
            if (ferror(f)) { int e = errno; free(buf); fclose(f); free(p); return io_error(e ? e : EIO); }
            break;
        }
    }
    fclose(f); free(p);
    buf[len] = '\0';
    if (!is_valid_utf8(buf, len)) { free(buf); return make_error_result("InvalidEncoding", "File is not valid UTF-8"); }
    VeloString *s = velo_string_from_bytes(buf, len);
    free(buf);
    return velo_result_ok((void*)s);
}

VeloResult* velo_fs_write_text(VeloString* path, VeloString* text) {
    if (!valid_path(path)) return io_error(EINVAL);
    char *p = path_to_cstr(path);
    if (!p) return make_error_result("IOFailure", "Out of memory");
    FILE *f = fopen(p, "wb");
    if (!f) { int e = errno; free(p); return io_error(e); }
    size_t n = text ? fwrite(text->data, 1, (size_t)text->len, f) : 0;
    size_t expected = text ? (size_t)text->len : 0;
    if (n != expected) { int e = errno; fclose(f); free(p); return io_error(e ? e : EIO); }
    if (fclose(f) != 0) { int e = errno; free(p); return io_error(e ? e : EIO); }
    free(p);
    return velo_result_ok(NULL);
}

VeloResult* velo_fs_list_directory(VeloString* path) {
    if (!valid_path(path)) return io_error(EINVAL);
    char *p = path_to_cstr(path);
    if (!p) return make_error_result("IOFailure", "Out of memory");
    DIR *d = opendir(p);
    if (!d) { int e = errno; free(p); return io_error(e); }
    size_t cap = 16, len = 0;
    VeloString **items = (VeloString**)malloc(sizeof(VeloString*) * cap);
    if (!items) { closedir(d); free(p); return make_error_result("IOFailure", "Out of memory"); }
    for (;;) {
        errno = 0;
        struct dirent *de = readdir(d);
        if (!de) {
            int error = errno;
            closedir(d);
            free(p);
            if (error) { free(items); return io_error(error); }
            break;
        }
        const char *n = de->d_name;
        if (strcmp(n, ".") == 0 || strcmp(n, "..") == 0) continue;
        if (!is_valid_utf8(n, strlen(n))) {
            closedir(d);
            free(items);
            free(p);
            return make_error_result("InvalidEncoding", "Directory entry is not valid UTF-8");
        }
        if (len == cap) {
            cap *= 2;
            VeloString **ni = (VeloString**)realloc(items, sizeof(VeloString*) * cap);
            if (!ni) { closedir(d); free(items); free(p); return make_error_result("IOFailure", "Out of memory"); }
            items = ni;
        }
        items[len++] = velo_string_from_cstr(n);
    }
    for (size_t i = 1; i < len; i++) {
        VeloString *key = items[i];
        size_t j = i;
        while (j > 0) {
            VeloString *a = items[j - 1], *b = key;
            size_t minl = (size_t)(a->len < b->len ? a->len : b->len);
            int c = memcmp(a->data, b->data, minl);
            if (c == 0) c = (a->len < b->len) ? -1 : (a->len > b->len) ? 1 : 0;
            if (c <= 0) break;
            items[j] = items[j - 1];
            j--;
        }
        items[j] = key;
    }
    VeloList *l = velo_list_new();
    for (size_t i = 0; i < len; i++) velo_list_append_inplace(l, (void*)items[i]);
    free(items);
    return velo_result_ok((void*)l);
}

VeloResult* velo_fs_create_directory(VeloString* path) {
    if (!valid_path(path)) return io_error(EINVAL);
    char *p = path_to_cstr(path);
    if (!p) return make_error_result("IOFailure", "Out of memory");
    if (mkdir(p, 0755) != 0) { int e = errno; free(p); return io_error(e); }
    free(p);
    return velo_result_ok(NULL);
}

/* ------------------------------------------------------------------ */
/* Testing runner support                                              */
/* ------------------------------------------------------------------ */

bool velo_test_execute(VeloTestFn fn, const char *name) {
    (void)name;
    g_test_failed = false;
    g_test_message[0] = '\0';
    g_test_active = true;
    if (setjmp(g_test_env) == 0) {
        if (fn) fn();
    } else {
        g_test_failed = true;
    }
    g_test_active = false;
    return !g_test_failed;
}

const char *velo_test_last_failure(void) {
    return g_test_message;
}

void velo_test_assert_fail(const char *msg, const char *file, int64_t line, int64_t col) {
    char buf[1024];
    if (file && file[0]) {
        snprintf(buf, sizeof(buf), "%s:%lld:%lld: error E1005: %s", file, (long long)line, (long long)col, msg ? msg : "assertion failed");
    } else {
        snprintf(buf, sizeof(buf), "error E1005: %s", msg ? msg : "assertion failed");
    }
    if (g_test_active) {
        snprintf(g_test_message, sizeof(g_test_message), "%s", buf);
        longjmp(g_test_env, 1);
    }
    fatal_at("E1005", msg ? msg : "assertion failed", file, line, col);
}

/* ------------------------------------------------------------------ */
/* Math                                                                */
/* ------------------------------------------------------------------ */

int64_t velo_math_abs_int(int64_t v) {
    if (v == INT64_MIN) velo_panic_overflow("Abs");
    return v < 0 ? -v : v;
}
double velo_math_abs_float(double v) { return fabs(v); }
int64_t velo_math_min_int(int64_t a, int64_t b) { return a < b ? a : b; }
double velo_math_min_float(double a, double b) {
    if (isnan(a) || isnan(b)) return NAN;
    return fmin(a, b);
}
int64_t velo_math_max_int(int64_t a, int64_t b) { return a > b ? a : b; }
double velo_math_max_float(double a, double b) {
    if (isnan(a) || isnan(b)) return NAN;
    return fmax(a, b);
}
double velo_math_floor(double v) { return floor(v); }
double velo_math_ceil(double v) { return ceil(v); }
double velo_math_round(double v) {
    if (isnan(v) || isinf(v)) return v;
    if (v >= 0) {
        double f = floor(v);
        double d = v - f;
        if (d > 0.5) return f + 1.0;
        if (d < 0.5) return f;
        return f + 1.0;
    }
    double c = ceil(v);
    double d = c - v;
    if (d > 0.5) return c - 1.0;
    if (d < 0.5) return c;
    return c - 1.0;
}

VeloResult* velo_math_sqrt(double v) {
    if (isnan(v) || isinf(v)) return make_error_result("NonFinite", "Value is not finite");
    if (v < 0.0) return make_error_result("DomainError", "Square root of negative value");
    return velo_result_ok(velo_box_float(sqrt(v)));
}
