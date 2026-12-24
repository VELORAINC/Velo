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

static int g_argc = 0;
static char **g_argv = NULL;

void velo_runtime_init(int argc, char **argv) { g_argc = argc; g_argv = argv; }
void velo_runtime_shutdown(void) {}

void velo_panic(const char *msg) {
    fprintf(stderr, "runtime error: %s\n", msg);
    exit(1);
}
void velo_panic_index(int64_t index, int64_t len) {
    fprintf(stderr, "runtime error: list index out of range: index %lld, length %lld\n", (long long)index, (long long)len);
    exit(1);
}
void velo_panic_divzero(void) { fprintf(stderr, "runtime error: integer division by zero\n"); exit(1); }
void velo_panic_overflow(const char *op) { fprintf(stderr, "runtime error: integer overflow in %s\n", op); exit(1); }

void* velo_alloc(size_t size) {
    void *p = calloc(1, size);
    if (!p) { fprintf(stderr, "runtime error: out of memory\n"); exit(1); }
    return p;
}

VeloString* velo_string_from_cstr(const char *s) {
    VeloString *r=(VeloString*)velo_alloc(sizeof(VeloString)); size_t n=strlen(s);
    r->data=(char*)velo_alloc(n+1); memcpy(r->data,s,n); r->data[n]='\0'; r->len=(int64_t)n; r->cap=(int64_t)n+1; return r;
}

static VeloString* velo_string_from_bytes(const char *buf, size_t n) {
    VeloString *r=(VeloString*)velo_alloc(sizeof(VeloString)); r->data=(char*)velo_alloc(n+1);
    if(n) memcpy(r->data,buf,n); r->data[n]='\0'; r->len=(int64_t)n; r->cap=(int64_t)n+1; return r;
}

VeloString* velo_string_concat(VeloString* a, VeloString* b) {
    size_t n=(size_t)a->len + (size_t)b->len; char *buf=(char*)velo_alloc(n+1);
    if(a->len>0) memcpy(buf,a->data,(size_t)a->len); if(b->len>0) memcpy(buf+a->len,b->data,(size_t)b->len); buf[n]='\0';
    VeloString *r=(VeloString*)velo_alloc(sizeof(VeloString)); r->data=buf; r->len=(int64_t)n; r->cap=(int64_t)n+1; return r;
}

VeloString* velo_string_from_int(int64_t v) {
    char buf[64]; snprintf(buf, sizeof(buf), "%lld", (long long)v);
    return velo_string_from_cstr(buf);
}
VeloString* velo_string_from_float(double v) {
    char buf[128];
    if (isnan(v)) return velo_string_from_cstr("NaN");
    if (isinf(v)) return velo_string_from_cstr(v < 0 ? "-Infinity" : "Infinity");
    // Use a representation that preserves value reasonably
    snprintf(buf, sizeof(buf), "%.17g", v);
    return velo_string_from_cstr(buf);
}
VeloString* velo_string_from_bool(bool v) { return velo_string_from_cstr(v ? "True" : "False"); }

static int utf8_encode(uint32_t cp, char out[4]) {
    if (cp <= 0x7F) { out[0]=(char)cp; return 1; }
    if (cp <= 0x7FF) { out[0]=(char)(0xC0|((cp>>6)&0x1F)); out[1]=(char)(0x80|(cp&0x3F)); return 2; }
    if (cp <= 0xFFFF) { out[0]=(char)(0xE0|((cp>>12)&0x0F)); out[1]=(char)(0x80|((cp>>6)&0x3F)); out[2]=(char)(0x80|(cp&0x3F)); return 3; }
    out[0]=(char)(0xF0|((cp>>18)&0x07)); out[1]=(char)(0x80|((cp>>12)&0x3F)); out[2]=(char)(0x80|((cp>>6)&0x3F)); out[3]=(char)(0x80|(cp&0x3F)); return 4;
}

VeloString* velo_string_from_char(int32_t cp) {
    char buf[4]; int n = utf8_encode((uint32_t)cp, buf);
    return velo_string_from_bytes(buf, (size_t)n);
}

bool velo_string_eq(VeloString* a, VeloString* b) {
    if (a->len != b->len) return false; if (a->len == 0) return true; return memcmp(a->data, b->data, (size_t)a->len) == 0;
}

/* UTF-8 helpers */
static int utf8_decode(const char *s, size_t len, size_t pos, uint32_t *out) {
    unsigned char b = (unsigned char)s[pos];
    size_t n; uint32_t cp;
    if ((b & 0x80) == 0) { n=1; cp=b; }
    else if ((b & 0xE0) == 0xC0) { n=2; cp=b&0x1F; }
    else if ((b & 0xF0) == 0xE0) { n=3; cp=b&0x0F; }
    else if ((b & 0xF8) == 0xF0) { n=4; cp=b&0x07; }
    else { *out = 0xFFFD; return 1; }
    if (pos + n > len) { *out = 0xFFFD; return 1; }
    for (size_t i=1;i<n;i++) { unsigned char c=(unsigned char)s[pos+i]; if ((c&0xC0)!=0x80){*out=0xFFFD; return 1;} cp=(cp<<6)|(c&0x3F); }
    *out = cp; return (int)n;
}

static int64_t utf8_count(const char *s, size_t len) {
    int64_t count = 0; size_t i=0; while (i<len) { uint32_t cp; i += (size_t)utf8_decode(s,len,i,&cp); count++; } return count;
}

static bool is_unicode_space(uint32_t cp) {
    // Basic unicode white space categories approximation covering common ones
    if (cp == 0x20 || cp == 0x09 || cp == 0x0A || cp == 0x0B || cp == 0x0C || cp == 0x0D) return true;
    if (cp == 0x85 || cp == 0xA0 || cp == 0x1680) return true;
    if (cp >= 0x2000 && cp <= 0x200A) return true;
    if (cp == 0x2028 || cp == 0x2029 || cp == 0x202F || cp == 0x205F || cp == 0x3000) return true;
    return false;
}

VeloString* velo_string_trim(VeloString* s) {
    if (s->len == 0) return velo_string_from_cstr("");
    size_t i = 0; size_t len = (size_t)s->len;
    while (i < len) { uint32_t cp; int n = utf8_decode(s->data, len, i, &cp); if (!is_unicode_space(cp)) break; i += (size_t)n; }
    size_t j = len;
    while (j > i) { size_t k = j - 1; while (k > i && (((unsigned char)s->data[k] & 0xC0) == 0x80)) k--;
        uint32_t cp; utf8_decode(s->data, len, k, &cp); if (!is_unicode_space(cp)) break; j = k; }
    return velo_string_from_bytes(s->data + i, j - i);
}

int64_t velo_string_length(VeloString* s) { return utf8_count(s->data, (size_t)s->len); }

bool velo_string_contains(VeloString* s, VeloString* part) {
    if (part->len == 0) return true; if (part->len > s->len) return false;
    for (size_t i=0; i + (size_t)part->len <= (size_t)s->len; i++) { if (memcmp(s->data + i, part->data, (size_t)part->len) == 0) return true; }
    return false;
}
bool velo_string_starts_with(VeloString* s, VeloString* prefix) {
    if (prefix->len > s->len) return false; return memcmp(s->data, prefix->data, (size_t)prefix->len) == 0;
}
bool velo_string_ends_with(VeloString* s, VeloString* suffix) {
    if (suffix->len > s->len) return false; return memcmp(s->data + (s->len - suffix->len), suffix->data, (size_t)suffix->len) == 0;
}

/* boxed helpers */
void* velo_box_int(int64_t v) { int64_t *p = (int64_t*)velo_alloc(sizeof(int64_t)); *p=v; return p; }
void* velo_box_float(double v) { double *p = (double*)velo_alloc(sizeof(double)); *p=v; return p; }
void* velo_box_bool(bool v) { bool *p = (bool*)velo_alloc(sizeof(bool)); *p=v; return p; }
void* velo_box_char(int32_t v) { int32_t *p = (int32_t*)velo_alloc(sizeof(int32_t)); *p=v; return p; }
void* velo_box_string(VeloString* v) { return (void*)v; }
int64_t velo_unbox_int(void *p) { return p ? *(int64_t*)p : 0; }
double velo_unbox_float(void *p) { return p ? *(double*)p : 0.0; }
bool velo_unbox_bool(void *p) { return p ? *(bool*)p : false; }
int32_t velo_unbox_char(void *p) { return p ? *(int32_t*)p : 0; }
VeloString* velo_unbox_string(void *p) { if (!p) return velo_string_from_cstr(""); return (VeloString*)p; }

/* list */
VeloList* velo_list_new(void) {
    VeloList *l = (VeloList*)velo_alloc(sizeof(VeloList));
    l->cap = 0; l->len = 0; l->items = NULL; return l;
}
VeloList* velo_list_clone(VeloList *l) {
    VeloList *n = velo_list_new();
    if (!l) return n;
    n->len = l->len; n->cap = l->len;
    if (n->cap > 0) { n->items = (void**)velo_alloc(sizeof(void*) * (size_t)n->cap); memcpy(n->items, l->items, sizeof(void*)*(size_t)n->len); }
    return n;
}
void velo_list_append_inplace(VeloList *l, void *value) {
    if (l->len >= l->cap) {
        int64_t nc = l->cap == 0 ? 4 : l->cap * 2;
        void **ni = (void**)velo_alloc(sizeof(void*) * (size_t)nc);
        if (l->items && l->len>0) memcpy(ni, l->items, sizeof(void*)*(size_t)l->len);
        l->items = ni; l->cap = nc;
    }
    l->items[l->len++] = value;
}
VeloList* velo_list_append(VeloList *l, void *value) {
    VeloList *n = velo_list_clone(l); velo_list_append_inplace(n, value); return n;
}
VeloList* velo_list_remove_at(VeloList *l, int64_t index) {
    if (!l || index < 0 || index >= l->len) velo_panic_index(index, l?l->len:0);
    VeloList *n = velo_list_new();
    n->len = l->len - 1; n->cap = n->len;
    if (n->cap > 0) {
        n->items = (void**)velo_alloc(sizeof(void*) * (size_t)n->cap);
        int64_t j=0; for (int64_t i=0;i<l->len;i++){ if(i==index) continue; n->items[j++]=l->items[i]; }
    }
    return n;
}
int64_t velo_list_length(VeloList *l) { return l ? l->len : 0; }
void* velo_list_get(VeloList *l, int64_t index) {
    if (!l || index < 0 || index >= l->len) velo_panic_index(index, l?l->len:0);
    return l->items[index];
}

/* simple map: linear scan by string key (sufficient for 0.1) */
VeloMap* velo_map_new(void) { VeloMap *m=(VeloMap*)velo_alloc(sizeof(VeloMap)); m->entries=NULL; m->len=0; m->cap=0; return m; }
VeloMap* velo_map_clone(VeloMap *m) {
    VeloMap *n=velo_map_new(); if(!m) return n; n->len=m->len; n->cap=m->cap;
    if (n->cap>0){ n->entries=(VeloMapEntry*)velo_alloc(sizeof(VeloMapEntry)*(size_t)n->cap); memcpy(n->entries,m->entries,sizeof(VeloMapEntry)*(size_t)n->cap); }
    return n;
}
static int64_t map_find(VeloMap *m, VeloString *key) {
    if (!m || !key) return -1;
    for (int64_t i=0;i<m->cap;i++) { if (m->entries[i].used && velo_string_eq(&m->entries[i].key, key)) return i; }
    return -1;
}
VeloMap* velo_map_insert(VeloMap *m, VeloString* key, void *value) {
    VeloMap *n = velo_map_clone(m);
    int64_t idx = map_find(n, key);
    if (idx >= 0) { n->entries[idx].value = value; return n; }
    for (int64_t i=0;i<n->cap;i++) {
        if (!n->entries[i].used) { n->entries[i].used=true; n->entries[i].key=*key; n->entries[i].value=value; n->len++; return n; }
    }
    int64_t oldCap = n->cap;
    int64_t nc = n->cap == 0 ? 4 : n->cap*2;
    VeloMapEntry *ne = (VeloMapEntry*)velo_alloc(sizeof(VeloMapEntry)*(size_t)nc);
    if (n->entries && n->cap>0) memcpy(ne, n->entries, sizeof(VeloMapEntry)*(size_t)n->cap);
    n->entries = ne; n->cap = nc;
    n->entries[oldCap].used = true; n->entries[oldCap].key = *key; n->entries[oldCap].value = value; n->len++;
    return n;
}
VeloMap* velo_map_remove(VeloMap *m, VeloString* key) {
    VeloMap *n = velo_map_clone(m);
    int64_t idx = map_find(n, key);
    if (idx >= 0) { n->entries[idx].used=false; n->entries[idx].value=NULL; n->len--; }
    return n;
}
bool velo_map_contains_key(VeloMap *m, VeloString* key) { return map_find(m, key) >= 0; }
VeloOption* velo_map_get(VeloMap *m, VeloString* key) {
    int64_t idx = map_find(m, key);
    if (idx < 0) return velo_option_none();
    return velo_option_some(m->entries[idx].value);
}
int64_t velo_map_length(VeloMap *m) { return m ? m->len : 0; }

/* option/result */
VeloOption* velo_option_some(void *value) { VeloOption *o=(VeloOption*)velo_alloc(sizeof(VeloOption)); o->tag=1; o->payload=value; return o; }
VeloOption* velo_option_none(void) { VeloOption *o=(VeloOption*)velo_alloc(sizeof(VeloOption)); o->tag=0; o->payload=NULL; return o; }
bool velo_option_is_some(VeloOption *o) { return o && o->tag == 1; }
void* velo_option_unwrap(VeloOption *o) { if (!o || o->tag!=1) velo_panic("unwrap on None"); return o->payload; }


static VeloError* make_error(const char *code, const char *msg) {
    VeloError *e=(VeloError*)velo_alloc(sizeof(VeloError)); e->code=velo_string_from_cstr(code); e->message=velo_string_from_cstr(msg); return e;
}

VeloResult* velo_result_ok(void *value) { VeloResult *r=(VeloResult*)velo_alloc(sizeof(VeloResult)); r->tag=0; r->payload=value; return r; }
VeloResult* velo_result_err(void *value) { VeloResult *r=(VeloResult*)velo_alloc(sizeof(VeloResult)); r->tag=1; r->payload=value; return r; }
bool velo_result_is_ok(VeloResult *r) { return r && r->tag == 0; }
void* velo_result_unwrap(VeloResult *r) { if (!r || r->tag!=0) velo_panic("unwrap on Err"); return r->payload; }
void* velo_result_unwrap_err(VeloResult *r) { if (!r || r->tag!=1) velo_panic("unwrap_err on Ok"); return r->payload; }
VeloString* velo_error_code(void *err) { if(!err) return velo_string_from_cstr(""); return ((VeloError*)err)->code; }
VeloString* velo_error_message(void *err) { if(!err) return velo_string_from_cstr(""); return ((VeloError*)err)->message; }

/* console */
VeloResult* velo_console_write(VeloString* s) {
    size_t n = fwrite(s->data, 1, (size_t)s->len, stdout);
    if (n != (size_t)s->len) return velo_result_err(make_error("IOFailure", "Failed to write to stdout"));
    fflush(stdout);
    return velo_result_ok(NULL);
}
VeloResult* velo_console_write_line(VeloString* s) {
    size_t n = fwrite(s->data, 1, (size_t)s->len, stdout);
    if (n != (size_t)s->len) return velo_result_err(make_error("IOFailure", "Failed to write to stdout"));
    if (fputc('\n', stdout) == EOF) return velo_result_err(make_error("IOFailure", "Failed to write to stdout"));
    fflush(stdout);
    return velo_result_ok(NULL);
}

static bool is_valid_utf8(const char *data, size_t len) {
    size_t i=0; while(i<len){ unsigned char b=(unsigned char)data[i]; size_t n; uint32_t minv;
        if(b<=0x7F){n=1;minv=0;} else if((b&0xE0)==0xC0){n=2;minv=0x80;} else if((b&0xF0)==0xE0){n=3;minv=0x800;} else if((b&0xF8)==0xF0){n=4;minv=0x10000;} else return false;
        if(i+n>len) return false; uint32_t cp=b & (n==1?0x7F:n==2?0x1F:n==3?0x0F:0x07);
        for(size_t k=1;k<n;k++){ unsigned char c=(unsigned char)data[i+k]; if((c&0xC0)!=0x80) return false; cp=(cp<<6)|(c&0x3F);} 
        if(cp<minv) return false; if(cp>0x10FFFF) return false; if(cp>=0xD800 && cp<=0xDFFF) return false; i+=n; }
    return true;
}

VeloResult* velo_console_read_line(void) {
    char *buf = NULL; size_t cap = 0; size_t len = 0; int c;
    while ((c = fgetc(stdin)) != EOF) {
        if (len + 1 >= cap) { size_t nc = cap == 0 ? 128 : cap*2; char *nb=(char*)realloc(buf,nc); if(!nb){ free(buf); return velo_result_err(make_error("IOFailure","Out of memory")); } buf=nb; cap=nc; }
        buf[len++] = (char)c;
        if (c == '\n') break;
    }
    if (c == EOF && len == 0) { free(buf); return velo_result_ok(velo_option_none()); }
    // strip line terminator
    size_t outLen = len;
    if (outLen > 0 && buf[outLen-1] == '\n') { outLen--; if (outLen > 0 && buf[outLen-1] == '\r') outLen--; }
    else if (outLen > 0 && buf[outLen-1] == '\r') { outLen--; }
    if (!is_valid_utf8(buf, outLen)) { free(buf); return velo_result_err(make_error("InvalidEncoding","Input is not valid UTF-8")); }
    VeloString *s = velo_string_from_bytes(buf ? buf : "", outLen);
    free(buf);
    return velo_result_ok(velo_option_some(velo_box_string(s)));
}

VeloList* velo_process_arguments(void) {
    VeloList *l = velo_list_new();
    for (int i=1;i<g_argc;i++) {
        // validate utf-8
        if (!is_valid_utf8(g_argv[i], strlen(g_argv[i]))) {
            fprintf(stderr, "error E1001: Invalid UTF-8 argument\n");
            exit(1);
        }
        velo_list_append_inplace(l, velo_box_string(velo_string_from_cstr(g_argv[i])));
    }
    return l;
}

/* conversions */
double velo_to_float(int64_t v) { return (double)v; }
VeloResult* velo_to_int(double v) {
    if (isnan(v) || isinf(v)) return velo_result_err(make_error("NonFinite", "Value is not finite"));
    if (v > 9223372036854775807.0 || v < -9223372036854775808.0) return velo_result_err(make_error("OutOfRange", "Value is out of Int range"));
    // truncate toward zero
    int64_t r = (int64_t)v;
    return velo_result_ok(velo_box_int(r));
}

/* string split/parse */
VeloList* velo_string_split(VeloString* s, VeloString* sep, int32_t *err) {
    VeloList *out = velo_list_new();
    if (sep->len == 0) { if(err) *err = 1; return out; }
    size_t i = 0;
    size_t last = 0;
    while (i + (size_t)sep->len <= (size_t)s->len) {
        if (memcmp(s->data + i, sep->data, (size_t)sep->len) == 0) {
            velo_list_append_inplace(out, velo_box_string(velo_string_from_bytes(s->data + last, i - last)));
            i += (size_t)sep->len;
            last = i;
        } else {
            i++;
        }
    }
    velo_list_append_inplace(out, velo_box_string(velo_string_from_bytes(s->data + last, (size_t)s->len - last)));
    if (err) *err = 0;
    return out;
}

static bool parse_int_str(const char *data, size_t len, int64_t *out) {
    if (len == 0) return false;
    size_t i = 0; bool neg = false;
    if (data[i] == '+' || data[i] == '-') { neg = data[i]=='-'; i++; if (i>=len) return false; }
    __int128 val = 0; bool any=false;
    for (; i<len; i++) { char c=data[i]; if (c<'0'||c>'9') return false; any=true; val = val*10 + (c-'0'); if (val > (__int128)9223372036854775807ULL + (neg?1:0)) return false; }
    if (!any) return false;
    if (neg) {
        if (val == (__int128)9223372036854775807ULL + 1) { *out = INT64_MIN; return true; }
        *out = -(int64_t)val;
    } else {
        if (val > (__int128)9223372036854775807ULL) return false;
        *out = (int64_t)val;
    }
    return true;
}

VeloResult* velo_string_parse_int(VeloString* s) {
    // trim? spec says consume all input; usually no trim. We'll not trim.
    int64_t v=0;
    // check format manually
    size_t len=(size_t)s->len; if(len==0) return velo_result_err(make_error("InvalidNumber","Invalid integer"));
    size_t i=0; bool neg=false; if(s->data[i]=='+'||s->data[i]=='-'){neg=s->data[i]=='-'; i++; if(i>=len) return velo_result_err(make_error("InvalidNumber","Invalid integer")); }
    __int128 val=0; bool any=false;
    for(;i<len;i++){ char c=s->data[i]; if(c<'0'||c>'9') return velo_result_err(make_error("InvalidNumber","Invalid integer")); any=true; val=val*10+(c-'0'); if(val > (__int128)9223372036854775807ULL + (neg?1:0)) return velo_result_err(make_error("OutOfRange","Integer out of range")); }
    if(!any) return velo_result_err(make_error("InvalidNumber","Invalid integer"));
    if(neg){ if(val == (__int128)9223372036854775807ULL+1) return velo_result_ok(velo_box_int(INT64_MIN)); return velo_result_ok(velo_box_int(-(int64_t)val)); }
    if(val > (__int128)9223372036854775807ULL) return velo_result_err(make_error("OutOfRange","Integer out of range"));
    return velo_result_ok(velo_box_int((int64_t)val));
}

VeloResult* velo_string_parse_float(VeloString* s) {
    size_t len=(size_t)s->len; if(len==0) return velo_result_err(make_error("InvalidNumber","Invalid float"));
    // validate chars
    for(size_t i=0;i<len;i++){ char c=s->data[i]; if(!((c>='0'&&c<='9')||c=='.'||c=='e'||c=='E'||c=='+'||c=='-')) return velo_result_err(make_error("InvalidNumber","Invalid float")); }
    // reject inf/nan text (not digits)
    // need to ensure it's a valid decimal float: use strtod but must consume all
    char *tmp = (char*)malloc(len+1); memcpy(tmp,s->data,len); tmp[len]='\0';
    char *end=NULL; errno=0; double v = strtod(tmp, &end);
    if (end != tmp+len) { free(tmp); return velo_result_err(make_error("InvalidNumber","Invalid float")); }
    if (errno == ERANGE) { /* may be inf */ }
    if (isnan(v) || isinf(v)) { free(tmp); return velo_result_err(make_error("OutOfRange","Float out of range")); }
    free(tmp);
    return velo_result_ok(velo_box_float(v));
}

/* filesystem */
VeloResult* velo_fs_read_text(VeloString* path) {
    char *p = (char*)malloc((size_t)path->len+1); memcpy(p,path->data,(size_t)path->len); p[path->len]='\0';
    FILE *f = fopen(p, "rb");
    if (!f) { free(p);
        if (errno==ENOENT) return velo_result_err(make_error("NotFound","File not found"));
        if (errno==EACCES) return velo_result_err(make_error("PermissionDenied","Permission denied"));
        if (errno==EISDIR) return velo_result_err(make_error("IsDirectory","Path is a directory"));
        return velo_result_err(make_error("IOFailure","Failed to open file"));
    }
    fseek(f,0,SEEK_END); long sz = ftell(f); fseek(f,0,SEEK_SET);
    if (sz < 0) { fclose(f); free(p); return velo_result_err(make_error("IOFailure","Failed to read file")); }
    char *buf=(char*)malloc((size_t)sz+1);
    size_t n=fread(buf,1,(size_t)sz,f);
    fclose(f); free(p);
    if (n != (size_t)sz) { free(buf); return velo_result_err(make_error("IOFailure","Failed to read file")); }
    buf[n]='\0';
    if (!is_valid_utf8(buf, n)) { free(buf); return velo_result_err(make_error("InvalidEncoding","File is not valid UTF-8")); }
    VeloString *s = velo_string_from_bytes(buf, n); free(buf);
    return velo_result_ok(velo_box_string(s));
}
VeloResult* velo_fs_write_text(VeloString* path, VeloString* text) {
    char *p=(char*)malloc((size_t)path->len+1); memcpy(p,path->data,(size_t)path->len); p[path->len]='\0';
    FILE *f=fopen(p,"wb");
    if(!f){ free(p);
        if(errno==ENOENT) return velo_result_err(make_error("NotFound","Path not found"));
        if(errno==EACCES) return velo_result_err(make_error("PermissionDenied","Permission denied"));
        if(errno==EISDIR) return velo_result_err(make_error("IsDirectory","Path is a directory"));
        return velo_result_err(make_error("IOFailure","Failed to open file"));
    }
    size_t n=fwrite(text->data,1,(size_t)text->len,f);
    if(n!=(size_t)text->len){ fclose(f); free(p); return velo_result_err(make_error("IOFailure","Failed to write file")); }
    if(fclose(f)!=0){ free(p); return velo_result_err(make_error("IOFailure","Failed to close file")); }
    free(p); return velo_result_ok(NULL);
}

static int cmp_strings(const void *a, const void *b) {
    const VeloString *sa = (const VeloString*)a;
    const VeloString *sb = (const VeloString*)b;
    size_t minl = (size_t)(sa->len < sb->len ? sa->len : sb->len);
    int c = memcmp(sa->data, sb->data, minl);
    if (c!=0) return c;
    if (sa->len < sb->len) return -1; if (sa->len > sb->len) return 1; return 0;
}

VeloResult* velo_fs_list_directory(VeloString* path) {
    char *p=(char*)malloc((size_t)path->len+1); memcpy(p,path->data,(size_t)path->len); p[path->len]='\0';
    DIR *d = opendir(p);
    if(!d){ free(p); return velo_result_err(make_error(errno==ENOENT?"NotFound":errno==EACCES?"PermissionDenied":"IOFailure", strerror(errno))); }
    size_t cap=16,len=0;
    VeloString **items=(VeloString**)malloc(sizeof(VeloString*)*cap);
    struct dirent *de;
    while((de=readdir(d))!=NULL){
        const char *n=de->d_name;
        if(strcmp(n,".")==0||strcmp(n,"..")==0) continue;
        if(len==cap){ cap*=2; VeloString **ni=(VeloString**)realloc(items,sizeof(VeloString*)*cap); if(!ni){closedir(d); free(p); return velo_result_err(make_error("IOFailure","Out of memory")); } items=ni; }
        items[len++] = velo_string_from_cstr(n);
    }
    closedir(d); free(p);
    /* sort */
    /* simple insertion sort by content */
    for(size_t i=1;i<len;i++){
        VeloString *key=items[i]; size_t j=i;
        while(j>0){
            VeloString *a=items[j-1], *b=key;
            size_t minl = (size_t)(a->len < b->len ? a->len : b->len);
            int c = memcmp(a->data,b->data,minl);
            if(c==0) c = (a->len<b->len)?-1:(a->len>b->len)?1:0;
            if(c<=0) break;
            items[j]=items[j-1]; j--;
        }
        items[j]=key;
    }
    VeloList *l=velo_list_new();
    for(size_t i=0;i<len;i++) velo_list_append_inplace(l, velo_box_string(items[i]));
    free(items);
    return velo_result_ok(l);
}
VeloResult* velo_fs_create_directory(VeloString* path) {
    char *p=(char*)malloc((size_t)path->len+1); memcpy(p,path->data,(size_t)path->len); p[path->len]='\0';
    if(mkdir(p, 0755)!=0){ free(p);
        if(errno==EEXIST) return velo_result_err(make_error("AlreadyExists","Path already exists"));
        if(errno==ENOENT) return velo_result_err(make_error("NotFound","Parent directory not found"));
        if(errno==EACCES) return velo_result_err(make_error("PermissionDenied","Permission denied"));
        return velo_result_err(make_error("IOFailure","Failed to create directory"));
    }
    free(p); return velo_result_ok(NULL);
}

/* math */
int64_t velo_math_abs_int(int64_t v) {
    if (v == INT64_MIN) velo_panic_overflow("Abs");
    return v < 0 ? -v : v;
}
double velo_math_abs_float(double v) { return fabs(v); }
int64_t velo_math_min_int(int64_t a, int64_t b) { return a < b ? a : b; }
double velo_math_min_float(double a, double b) { if (isnan(a) || isnan(b)) return NAN; return fmin(a,b); }
int64_t velo_math_max_int(int64_t a, int64_t b) { return a > b ? a : b; }
double velo_math_max_float(double a, double b) { if (isnan(a) || isnan(b)) return NAN; return fmax(a,b); }
double velo_math_floor(double v) { return floor(v); }
double velo_math_ceil(double v) { return ceil(v); }
double velo_math_round(double v) {
    // ties away from zero
    if (isnan(v) || isinf(v)) return v;
    if (v >= 0) {
        double f = floor(v);
        double d = v - f;
        if (d > 0.5) return f + 1.0;
        if (d < 0.5) return f;
        return f + 1.0; // tie away from zero
    } else {
        double c = ceil(v);
        double d = c - v; // distance to ceil (toward zero)
        if (d > 0.5) return c - 1.0;
        if (d < 0.5) return c;
        return c - 1.0; // tie away from zero (more negative)
    }
}

VeloResult* velo_math_sqrt(double v) {
    if (isnan(v) || isinf(v)) return velo_result_err(make_error("NonFinite","Value is not finite"));
    if (v < 0.0) return velo_result_err(make_error("DomainError","Square root of negative value"));
    return velo_result_ok(velo_box_float(sqrt(v)));
}
