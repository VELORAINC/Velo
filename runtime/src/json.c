/* Minimal JSON DOM for the standard library.
 *
 * The parser is recursive descent over a copied, NUL-terminated buffer. Nodes
 * are exposed as opaque pointers through the C ABI; the Velo wrappers in
 * `stdlib/os/json.vl` provide typed accessors.
 */
#include "velo_rt.h"

#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef enum {
    VELO_JSON_NULL = 0,
    VELO_JSON_BOOL = 1,
    VELO_JSON_INT = 2,
    VELO_JSON_DOUBLE = 3,
    VELO_JSON_STRING = 4,
    VELO_JSON_ARRAY = 5,
    VELO_JSON_OBJECT = 6
} velo_json_kind;

typedef struct velo_json_node {
    int type;
    int boolean;
    int64_t integer;
    double number;
    char* string;
    int64_t string_len;
    struct velo_json_node** items;
    int64_t len;
    int64_t cap;
    char** keys;
    int64_t* key_lens;
} velo_json_node;

typedef struct {
    const char* text;
    int64_t len;
    int64_t pos;
    int failed;
} velo_json_parser;

static velo_json_node* node_new(int type) {
    velo_json_node* node = calloc(1, sizeof(velo_json_node));
    if (node == NULL) {
        velo_out_of_memory();
    }
    node->type = type;
    return node;
}

static void skip_ws(velo_json_parser* p) {
    while (p->pos < p->len) {
        char c = p->text[p->pos];
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
            p->pos += 1;
        } else {
            break;
        }
    }
}

static int is_hex(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

static int hex_value(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    return c - 'A' + 10;
}

static void append_utf8(char** buffer, int64_t* len, int64_t* cap, uint32_t cp) {
    char out[4];
    int n = 0;
    if (cp < 0x80) {
        out[n++] = (char)cp;
    } else if (cp < 0x800) {
        out[n++] = (char)(0xC0 | (cp >> 6));
        out[n++] = (char)(0x80 | (cp & 0x3F));
    } else if (cp < 0x10000) {
        out[n++] = (char)(0xE0 | (cp >> 12));
        out[n++] = (char)(0x80 | ((cp >> 6) & 0x3F));
        out[n++] = (char)(0x80 | (cp & 0x3F));
    } else {
        out[n++] = (char)(0xF0 | (cp >> 18));
        out[n++] = (char)(0x80 | ((cp >> 12) & 0x3F));
        out[n++] = (char)(0x80 | ((cp >> 6) & 0x3F));
        out[n++] = (char)(0x80 | (cp & 0x3F));
    }
    if (*len + n > *cap) {
        int64_t next = *cap == 0 ? 32 : *cap * 2;
        while (next < *len + n) {
            next *= 2;
        }
        *buffer = realloc(*buffer, (size_t)next);
        if (*buffer == NULL) {
            velo_out_of_memory();
        }
        *cap = next;
    }
    memcpy(*buffer + *len, out, (size_t)n);
    *len += n;
}

static char* parse_string(velo_json_parser* p, int64_t* out_len) {
    if (p->pos >= p->len || p->text[p->pos] != '"') {
        p->failed = 1;
        return NULL;
    }
    p->pos += 1;
    char* buffer = NULL;
    int64_t len = 0;
    int64_t cap = 0;
    while (p->pos < p->len) {
        char c = p->text[p->pos];
        if (c == '"') {
            p->pos += 1;
            if (buffer == NULL) {
                buffer = malloc(1);
                if (buffer == NULL) {
                    velo_out_of_memory();
                }
            }
            *out_len = len;
            return buffer;
        }
        if (c == '\\') {
            p->pos += 1;
            if (p->pos >= p->len) {
                break;
            }
            char esc = p->text[p->pos++];
            switch (esc) {
                case '"': append_utf8(&buffer, &len, &cap, '"'); break;
                case '\\': append_utf8(&buffer, &len, &cap, '\\'); break;
                case '/': append_utf8(&buffer, &len, &cap, '/'); break;
                case 'b': append_utf8(&buffer, &len, &cap, 8); break;
                case 'f': append_utf8(&buffer, &len, &cap, 12); break;
                case 'n': append_utf8(&buffer, &len, &cap, 10); break;
                case 'r': append_utf8(&buffer, &len, &cap, 13); break;
                case 't': append_utf8(&buffer, &len, &cap, 9); break;
                case 'u': {
                    if (p->pos + 4 > p->len) {
                        p->failed = 1;
                        free(buffer);
                        return NULL;
                    }
                    uint32_t cp = 0;
                    for (int i = 0; i < 4; i++) {
                        char h = p->text[p->pos + i];
                        if (!is_hex(h)) {
                            p->failed = 1;
                            free(buffer);
                            return NULL;
                        }
                        cp = (cp << 4) | (uint32_t)hex_value(h);
                    }
                    p->pos += 4;
                    // Surrogate pair
                    if (cp >= 0xD800 && cp <= 0xDBFF && p->pos + 6 <= p->len
                        && p->text[p->pos] == '\\' && p->text[p->pos + 1] == 'u') {
                        uint32_t low = 0;
                        int ok = 1;
                        for (int i = 0; i < 4; i++) {
                            char h = p->text[p->pos + 2 + i];
                            if (!is_hex(h)) { ok = 0; break; }
                            low = (low << 4) | (uint32_t)hex_value(h);
                        }
                        if (ok && low >= 0xDC00 && low <= 0xDFFF) {
                            cp = 0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
                            p->pos += 6;
                        }
                    }
                    append_utf8(&buffer, &len, &cap, cp);
                    break;
                }
                default:
                    p->failed = 1;
                    free(buffer);
                    return NULL;
            }
        } else {
            append_utf8(&buffer, &len, &cap, (unsigned char)c);
            p->pos += 1;
        }
    }
    p->failed = 1;
    free(buffer);
    return NULL;
}

static velo_json_node* parse_value(velo_json_parser* p);

static velo_json_node* parse_array(velo_json_parser* p) {
    velo_json_node* node = node_new(VELO_JSON_ARRAY);
    p->pos += 1;
    skip_ws(p);
    if (p->pos < p->len && p->text[p->pos] == ']') {
        p->pos += 1;
        return node;
    }
    for (;;) {
        velo_json_node* item = parse_value(p);
        if (item == NULL) {
            return node;
        }
        if (node->len == node->cap) {
            node->cap = node->cap == 0 ? 8 : node->cap * 2;
            node->items = realloc(node->items, (size_t)node->cap * sizeof(velo_json_node*));
            if (node->items == NULL) {
                velo_out_of_memory();
            }
        }
        node->items[node->len++] = item;
        skip_ws(p);
        if (p->pos < p->len && p->text[p->pos] == ',') {
            p->pos += 1;
            skip_ws(p);
            continue;
        }
        if (p->pos < p->len && p->text[p->pos] == ']') {
            p->pos += 1;
            return node;
        }
        p->failed = 1;
        return node;
    }
}

static velo_json_node* parse_object(velo_json_parser* p) {
    velo_json_node* node = node_new(VELO_JSON_OBJECT);
    p->pos += 1;
    skip_ws(p);
    if (p->pos < p->len && p->text[p->pos] == '}') {
        p->pos += 1;
        return node;
    }
    for (;;) {
        int64_t key_len = 0;
        char* key = parse_string(p, &key_len);
        if (key == NULL) {
            return node;
        }
        skip_ws(p);
        if (p->pos >= p->len || p->text[p->pos] != ':') {
            free(key);
            p->failed = 1;
            return node;
        }
        p->pos += 1;
        skip_ws(p);
        velo_json_node* value = parse_value(p);
        if (value == NULL) {
            free(key);
            return node;
        }
        if (node->len == node->cap) {
            node->cap = node->cap == 0 ? 8 : node->cap * 2;
            node->items = realloc(node->items, (size_t)node->cap * sizeof(velo_json_node*));
            node->keys = realloc(node->keys, (size_t)node->cap * sizeof(char*));
            node->key_lens = realloc(node->key_lens, (size_t)node->cap * sizeof(int64_t));
            if (node->items == NULL || node->keys == NULL || node->key_lens == NULL) {
                velo_out_of_memory();
            }
        }
        node->items[node->len] = value;
        node->keys[node->len] = key;
        node->key_lens[node->len] = key_len;
        node->len += 1;
        skip_ws(p);
        if (p->pos < p->len && p->text[p->pos] == ',') {
            p->pos += 1;
            skip_ws(p);
            continue;
        }
        if (p->pos < p->len && p->text[p->pos] == '}') {
            p->pos += 1;
            return node;
        }
        p->failed = 1;
        return node;
    }
}

static velo_json_node* parse_value(velo_json_parser* p) {
    skip_ws(p);
    if (p->pos >= p->len) {
        p->failed = 1;
        return NULL;
    }
    char c = p->text[p->pos];
    if (c == '{') {
        return parse_object(p);
    }
    if (c == '[') {
        return parse_array(p);
    }
    if (c == '"') {
        int64_t len = 0;
        char* text = parse_string(p, &len);
        if (text == NULL) {
            return NULL;
        }
        velo_json_node* node = node_new(VELO_JSON_STRING);
        node->string = text;
        node->string_len = len;
        return node;
    }
    if (c == 't' && p->pos + 4 <= p->len && memcmp(p->text + p->pos, "true", 4) == 0) {
        p->pos += 4;
        velo_json_node* node = node_new(VELO_JSON_BOOL);
        node->boolean = 1;
        return node;
    }
    if (c == 'f' && p->pos + 5 <= p->len && memcmp(p->text + p->pos, "false", 5) == 0) {
        p->pos += 5;
        velo_json_node* node = node_new(VELO_JSON_BOOL);
        node->boolean = 0;
        return node;
    }
    if (c == 'n' && p->pos + 4 <= p->len && memcmp(p->text + p->pos, "null", 4) == 0) {
        p->pos += 4;
        return node_new(VELO_JSON_NULL);
    }
    // number
    int start = (int)p->pos;
    if (p->text[p->pos] == '-') {
        p->pos += 1;
    }
    int is_double = 0;
    while (p->pos < p->len) {
        char d = p->text[p->pos];
        if (d >= '0' && d <= '9') {
            p->pos += 1;
        } else if (d == '.' || d == 'e' || d == 'E' || d == '+' || d == '-') {
            is_double = is_double || d == '.' || d == 'e' || d == 'E';
            p->pos += 1;
        } else {
            break;
        }
    }
    if (p->pos == (int64_t)start) {
        p->failed = 1;
        return NULL;
    }
    char* buffer = malloc((size_t)(p->pos - start + 1));
    if (buffer == NULL) {
        velo_out_of_memory();
    }
    memcpy(buffer, p->text + start, (size_t)(p->pos - start));
    buffer[p->pos - start] = '\0';
    if (is_double) {
        velo_json_node* node = node_new(VELO_JSON_DOUBLE);
        node->number = strtod(buffer, NULL);
        free(buffer);
        return node;
    }
    velo_json_node* node = node_new(VELO_JSON_INT);
    node->integer = strtoll(buffer, NULL, 10);
    free(buffer);
    return node;
}

static void node_free(velo_json_node* node) {
    if (node == NULL) {
        return;
    }
    for (int64_t i = 0; i < node->len; i++) {
        node_free(node->items[i]);
        if (node->keys != NULL) {
            free(node->keys[i]);
        }
    }
    free(node->items);
    free(node->keys);
    free(node->key_lens);
    free(node->string);
    free(node);
}

static char* g_json_error = NULL;

void* velo_json_parse(velo_string text) {
    char* copy = velo_string_to_cstr(text);
    velo_json_parser parser = { copy, text.len, 0, 0 };
    velo_json_node* node = parse_value(&parser);
    skip_ws(&parser);
    free(copy);
    if (node == NULL || parser.failed || parser.pos != parser.len) {
        free(g_json_error);
        const char* message = "invalid JSON";
        size_t message_len = strlen(message);
        g_json_error = malloc(message_len + 1);
        if (g_json_error == NULL) {
            velo_out_of_memory();
        }
        memcpy(g_json_error, message, message_len + 1);
        node_free(node);
        return NULL;
    }
    return node;
}

velo_string velo_json_error(void) {
    if (g_json_error == NULL) {
        return velo_string_new_copy("", 0);
    }
    return velo_string_new_copy(g_json_error, (int64_t)strlen(g_json_error));
}

int64_t velo_json_type(void* raw) {
    velo_json_node* node = (velo_json_node*)raw;
    return node == NULL ? 0 : node->type;
}

int64_t velo_json_int(void* raw) {
    velo_json_node* node = (velo_json_node*)raw;
    if (node == NULL) return 0;
    if (node->type == VELO_JSON_BOOL) return node->boolean;
    if (node->type == VELO_JSON_DOUBLE) return (int64_t)node->number;
    return node->integer;
}

double velo_json_number(void* raw) {
    velo_json_node* node = (velo_json_node*)raw;
    if (node == NULL) return 0.0;
    if (node->type == VELO_JSON_INT) return (double)node->integer;
    if (node->type == VELO_JSON_BOOL) return node->boolean ? 1.0 : 0.0;
    return node->number;
}

int64_t velo_json_bool(void* raw) {
    velo_json_node* node = (velo_json_node*)raw;
    if (node == NULL) return 0;
    if (node->type == VELO_JSON_BOOL) return node->boolean;
    return node->type != VELO_JSON_NULL;
}

velo_string velo_json_string(void* raw) {
    velo_json_node* node = (velo_json_node*)raw;
    if (node == NULL || node->type != VELO_JSON_STRING) {
        return velo_string_new_copy("", 0);
    }
    return velo_string_new_copy(node->string, node->string_len);
}

int64_t velo_json_len(void* raw) {
    velo_json_node* node = (velo_json_node*)raw;
    return node == NULL ? 0 : node->len;
}

void* velo_json_at(void* raw, int64_t index) {
    velo_json_node* node = (velo_json_node*)raw;
    if (node == NULL || index < 0 || index >= node->len) {
        return NULL;
    }
    return node->items[index];
}

void* velo_json_get(void* raw, velo_string key) {
    velo_json_node* node = (velo_json_node*)raw;
    if (node == NULL || node->type != VELO_JSON_OBJECT) {
        return NULL;
    }
    for (int64_t i = 0; i < node->len; i++) {
        if (node->key_lens[i] == key.len
            && memcmp(node->keys[i], key.data, (size_t)key.len) == 0) {
            return node->items[i];
        }
    }
    return NULL;
}

velo_string velo_json_key(void* raw, int64_t index) {
    velo_json_node* node = (velo_json_node*)raw;
    if (node == NULL || node->type != VELO_JSON_OBJECT || index < 0 || index >= node->len) {
        return velo_string_new_copy("", 0);
    }
    return velo_string_new_copy(node->keys[index], node->key_lens[index]);
}

void velo_json_free(void* raw) {
    node_free((velo_json_node*)raw);
}
