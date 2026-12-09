/* Reference counting for class instances.
 *
 * Every object begins with a fixed header (meta, strong, weak). The metadata
 * block carries a destroy function pointer at slot 2; `velo_release` calls it
 * when the strong count reaches zero. The destroy function runs `deinit`,
 * releases owned fields, and finally frees the object (or keeps the header
 * alive while weak references remain).
 */
#include "velo_rt.h"

#include <stdlib.h>
#include <string.h>

typedef void (*velo_destroy_fn)(void*);

static velo_destroy_fn velo_destroy_of(void* obj) {
    void* meta = ((void**)obj)[0];
    void** slots = (void**)meta;
    return (velo_destroy_fn)slots[2];
}

void velo_retain(void* obj) {
    if (obj == NULL) {
        return;
    }
    ((velo_object_header*)obj)->strong += 1;
}

void velo_release(void* obj) {
    if (obj == NULL) {
        return;
    }
    velo_object_header* header = (velo_object_header*)obj;
    header->strong -= 1;
    if (header->strong > 0) {
        return;
    }
    velo_destroy_fn destroy = velo_destroy_of(obj);
    destroy(obj);
}

void* velo_weak_init(void* obj) {
    if (obj == NULL) {
        return NULL;
    }
    ((velo_object_header*)obj)->weak += 1;
    return obj;
}

void* velo_weak_load(void* obj) {
    if (obj == NULL) {
        return NULL;
    }
    /* A dead-but-not-yet-freed header has its meta cleared to NULL. */
    if (((void**)obj)[0] == NULL) {
        return NULL;
    }
    return obj;
}

void velo_weak_release(void* obj) {
    if (obj == NULL) {
        return;
    }
    velo_object_header* header = (velo_object_header*)obj;
    if (header->weak > 0) {
        header->weak -= 1;
    }
    if (header->weak == 0 && header->strong == 0) {
        free(obj);
    }
}
