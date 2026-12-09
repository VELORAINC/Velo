/* Mutable byte buffers and UTF-8 conversion. */
#include "velo_rt.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    unsigned char* data;
    int64_t len;
    int64_t cap;
} velo_bytes;

static void bytes_ensure(velo_bytes* b, int64_t extra) {
    if (b->len + extra <= b->cap) {
        return;
    }
    int64_t next = b->cap == 0 ? 64 : b->cap * 2;
    while (next < b->len + extra) {
        next *= 2;
    }
    unsigned char* grown = realloc(b->data, (size_t)next);
    if (grown == NULL) {
        velo_out_of_memory();
    }
    b->data = grown;
    b->cap = next;
}

void* velo_bytes_new(int64_t capacity) {
    velo_bytes* b = calloc(1, sizeof(velo_bytes));
    if (b == NULL) {
        velo_out_of_memory();
    }
    if (capacity > 0) {
        b->data = malloc((size_t)capacity);
        if (b->data == NULL) {
            velo_out_of_memory();
        }
        b->cap = capacity;
    }
    return b;
}

void* velo_bytes_from_string(velo_string text) {
    velo_bytes* b = velo_bytes_new(text.len);
    if (text.len > 0) {
        memcpy(b->data, text.data, (size_t)text.len);
        b->len = text.len;
    }
    return b;
}

void* velo_fs_read_bytes(velo_string path) {
    char* cpath = velo_string_to_cstr(path);
    FILE* file = fopen(cpath, "rb");
    free(cpath);
    if (file == NULL) {
        return NULL;
    }
    velo_bytes* b = velo_bytes_new(0);
    unsigned char chunk[8192];
    size_t n;
    while ((n = fread(chunk, 1, sizeof(chunk), file)) > 0) {
        bytes_ensure(b, (int64_t)n);
        memcpy(b->data + b->len, chunk, n);
        b->len += (int64_t)n;
    }
    fclose(file);
    return b;
}

int64_t velo_bytes_len(void* raw) {
    velo_bytes* b = (velo_bytes*)raw;
    return b == NULL ? 0 : b->len;
}

int64_t velo_bytes_get(void* raw, int64_t index) {
    velo_bytes* b = (velo_bytes*)raw;
    if (b == NULL || index < 0 || index >= b->len) {
        return -1;
    }
    return (int64_t)b->data[index];
}

void velo_bytes_set(void* raw, int64_t index, int64_t value) {
    velo_bytes* b = (velo_bytes*)raw;
    if (b == NULL || index < 0 || index >= b->len) {
        return;
    }
    b->data[index] = (unsigned char)(value & 0xFF);
}

void velo_bytes_push(void* raw, int64_t value) {
    velo_bytes* b = (velo_bytes*)raw;
    if (b == NULL) {
        return;
    }
    bytes_ensure(b, 1);
    b->data[b->len++] = (unsigned char)(value & 0xFF);
}

void velo_bytes_append_string(void* raw, velo_string text) {
    velo_bytes* b = (velo_bytes*)raw;
    if (b == NULL || text.len <= 0) {
        return;
    }
    bytes_ensure(b, text.len);
    memcpy(b->data + b->len, text.data, (size_t)text.len);
    b->len += text.len;
}

int64_t velo_bytes_is_valid_utf8(void* raw) {
    velo_bytes* b = (velo_bytes*)raw;
    if (b == NULL || b->len == 0) {
        return 1;
    }
    velo_string view;
    view.data = (const char*)b->data;
    view.len = b->len;
    return velo_string_is_valid_utf8(view);
}

velo_string velo_bytes_to_string_lossy(void* raw) {
    velo_bytes* b = (velo_bytes*)raw;
    if (b == NULL || b->len == 0) {
        return velo_string_new_copy("", 0);
    }
    char* out = malloc((size_t)(b->len * 3 + 1));
    if (out == NULL) {
        velo_out_of_memory();
    }
    int64_t at = 0;
    int64_t i = 0;
    while (i < b->len) {
        unsigned char c = b->data[i];
        int need = 0;
        uint32_t cp = 0;
        if (c < 0x80) {
            out[at++] = (char)c;
            i += 1;
            continue;
        } else if ((c & 0xE0) == 0xC0) {
            need = 1;
            cp = c & 0x1F;
        } else if ((c & 0xF0) == 0xE0) {
            need = 2;
            cp = c & 0x0F;
        } else if ((c & 0xF8) == 0xF0) {
            need = 3;
            cp = c & 0x07;
        } else {
            out[at++] = (char)0xEF;
            out[at++] = (char)0xBF;
            out[at++] = (char)0xBD;
            i += 1;
            continue;
        }
        int ok = i + need < b->len;
        if (ok) {
            for (int k = 1; k <= need; k++) {
                unsigned char cc = b->data[i + k];
                if ((cc & 0xC0) != 0x80) {
                    ok = 0;
                    break;
                }
                cp = (cp << 6) | (cc & 0x3F);
            }
        }
        if (ok && ((need == 1 && cp < 0x80) || (need == 2 && cp < 0x800)
                   || (need == 3 && cp < 0x10000) || cp > 0x10FFFF
                   || (cp >= 0xD800 && cp <= 0xDFFF))) {
            ok = 0;
        }
        if (ok) {
            memcpy(out + at, b->data + i, (size_t)(need + 1));
            at += need + 1;
            i += need + 1;
        } else {
            out[at++] = (char)0xEF;
            out[at++] = (char)0xBF;
            out[at++] = (char)0xBD;
            i += 1;
        }
    }
    velo_string result = velo_string_new_copy(out, at);
    free(out);
    return result;
}

velo_string velo_bytes_to_hex(void* raw) {
    static const char* digits = "0123456789abcdef";
    velo_bytes* b = (velo_bytes*)raw;
    if (b == NULL) {
        return velo_string_new_copy("", 0);
    }
    char* out = malloc((size_t)(b->len * 2 + 1));
    if (out == NULL) {
        velo_out_of_memory();
    }
    for (int64_t i = 0; i < b->len; i++) {
        out[i * 2] = digits[b->data[i] >> 4];
        out[i * 2 + 1] = digits[b->data[i] & 0x0F];
    }
    velo_string result = velo_string_new_copy(out, b->len * 2);
    free(out);
    return result;
}

void velo_bytes_free(void* raw) {
    velo_bytes* b = (velo_bytes*)raw;
    if (b == NULL) {
        return;
    }
    free(b->data);
    free(b);
}
