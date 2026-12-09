// Minimal ABI smoke test. Build with:
//   clang -I runtime/include runtime/tests/smoke.c runtime/src/alloc.c \
//         runtime/src/string.c runtime/src/panic.c runtime/src/entry.c \
//         -o /tmp/velo-rt-test
#include "velo_rt.h"

#include <assert.h>
#include <stdlib.h>
#include <string.h>

static void test_strings(void) {
    velo_string a = velo_to_string_int(-42);
    assert(a.len == 3);
    assert(memcmp(a.data, "-42", 3) == 0);
    velo_string b = velo_to_string_bool(true);
    assert(b.len == 4);
    assert(memcmp(b.data, "true", 4) == 0);
    velo_string c = velo_string_concat(a, b);
    assert(c.len == 7);
    assert(memcmp(c.data, "-42true", 7) == 0);
    assert(velo_string_eq(a, a));
    assert(!velo_string_eq(a, b));
}

static void test_list(void) {
    velo_list list;
    velo_list_init(&list);
    for (int64_t i = 0; i < 5; i++) {
        velo_list_append(&list, &i, sizeof(i));
    }
    assert(velo_list_len(&list) == 5);
    assert(*(int64_t*)velo_list_at(&list, 3) == 3);
}

static void test_map(void) {
    velo_map map;
    velo_map_init(&map);
    int64_t key = 7;
    int64_t value = 99;
    velo_map_set(&map, &key, &value, sizeof(key), sizeof(value), 1);
    int64_t* found = (int64_t*)velo_map_get(&map, &key, sizeof(key), sizeof(value), 1);
    assert(found != NULL && *found == 99);
    assert(velo_map_len(&map) == 1);
}

static int arc_destroyed = 0;

static void test_destroy(void* obj) {
    arc_destroyed += 1;
    velo_object_header* header = (velo_object_header*)obj;
    if (header->weak == 0) {
        free(obj);
    } else {
        ((void**)obj)[0] = NULL;
    }
}

static void test_arc(void) {
    void* meta[3] = {(void*)1, NULL, (void*)test_destroy};
    velo_object_header* obj = calloc(1, sizeof(velo_object_header));
    assert(obj != NULL);
    obj->meta = meta;
    obj->strong = 1;
    obj->weak = 0;

    velo_retain(obj);
    assert(obj->strong == 2);
    velo_release(obj);
    assert(arc_destroyed == 0 && obj->strong == 1);

    assert(velo_weak_init(obj) == obj);
    assert(obj->weak == 1);
    velo_release(obj);
    assert(arc_destroyed == 1);
    assert(velo_weak_load(obj) == NULL);

    velo_weak_release(obj);
}

int main(void) {
    test_strings();
    test_list();
    test_map();
    test_arc();
    return 0;
}
