#include "velo_rt.h"

#include <stdatomic.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

struct VeloString {
    atomic_size_t references;
    velo_string view;
    char data[];
};

struct VeloList {
    atomic_size_t references;
    velo_list view;
    unsigned char data[];
};

void velo_rt_abi_v2(void) {}

VeloString* velo_string_handle_new(const char* data, int64_t len) {
    if (len < 0 || (len != 0 && data == NULL) ||
        (uint64_t)len > SIZE_MAX - sizeof(VeloString) - 1) {
        return NULL;
    }
    VeloString* handle = malloc(sizeof(*handle) + (size_t)len + 1);
    if (handle == NULL) {
        return NULL;
    }
    atomic_init(&handle->references, 1);
    if (len != 0) {
        memcpy(handle->data, data, (size_t)len);
    }
    handle->data[len] = '\0';
    handle->view = (velo_string){handle->data, len};
    return handle;
}

VeloString* velo_string_handle_retain(VeloString* handle) {
    if (handle != NULL) {
        atomic_fetch_add_explicit(&handle->references, 1, memory_order_relaxed);
    }
    return handle;
}

void velo_string_handle_release(VeloString* handle) {
    if (handle != NULL &&
        atomic_fetch_sub_explicit(&handle->references, 1, memory_order_acq_rel) == 1) {
        free(handle);
    }
}

velo_string velo_string_handle_view(const VeloString* handle) {
    return handle != NULL ? handle->view : (velo_string){NULL, 0};
}

VeloList* velo_list_handle_new(const void* data, int64_t len, int64_t stride) {
    if (len < 0 || stride <= 0 || (len != 0 && data == NULL) ||
        (uint64_t)len > (SIZE_MAX - sizeof(VeloList)) / (uint64_t)stride) {
        return NULL;
    }
    const size_t bytes = (size_t)len * (size_t)stride;
    VeloList* handle = malloc(sizeof(*handle) + bytes);
    if (handle == NULL) {
        return NULL;
    }
    atomic_init(&handle->references, 1);
    if (bytes != 0) {
        memcpy(handle->data, data, bytes);
    }
    handle->view = (velo_list){handle->data, len, len, stride};
    return handle;
}

VeloList* velo_list_handle_retain(VeloList* handle) {
    if (handle != NULL) {
        atomic_fetch_add_explicit(&handle->references, 1, memory_order_relaxed);
    }
    return handle;
}

void velo_list_handle_release(VeloList* handle) {
    if (handle != NULL &&
        atomic_fetch_sub_explicit(&handle->references, 1, memory_order_acq_rel) == 1) {
        free(handle);
    }
}

velo_list velo_list_handle_view(const VeloList* handle) {
    return handle != NULL ? handle->view : (velo_list){0};
}
