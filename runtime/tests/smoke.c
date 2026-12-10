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

static void test_unicode(void) {
    velo_string n = velo_string_new_copy("\xC3\xB1", 2);
    assert(velo_string_grapheme_count(n) == 1);
    assert(velo_string_char_count(n) == 1);
    assert(velo_string_display_width(n) == 1);

    velo_string combining = velo_string_new_copy("e\xCC\x81", 3);
    assert(velo_string_grapheme_count(combining) == 1);
    assert(velo_string_char_count(combining) == 2);
    assert(velo_string_display_width(combining) == 1);

    velo_string family = velo_string_new_copy(
        "\xF0\x9F\x91\xA9\xE2\x80\x8D\xF0\x9F\x91\xA9\xE2\x80\x8D"
        "\xF0\x9F\x91\xA7",
        18);
    assert(velo_string_grapheme_count(family) == 1);
    assert(velo_string_display_width(family) == 2);

    velo_string flags = velo_string_new_copy(
        "\xF0\x9F\x87\xAA\xF0\x9F\x87\xB8\xF0\x9F\x87\xAB\xF0\x9F\x87\xB7",
        16);
    assert(velo_string_grapheme_count(flags) == 2);
    assert(velo_string_display_width(flags) == 4);
    assert(velo_string_grapheme_to_byte(flags, 1) == 8);
    assert(velo_string_byte_to_grapheme(flags, 8) == 1);

    velo_string lines = velo_string_new_copy("a\r\nb\nc", 6);
    assert(velo_string_line_count(lines) == 3);
    velo_string second = velo_string_line_at(lines, 1);
    assert(second.len == 1 && second.data[0] == 'b');

    velo_string source = velo_string_new_copy("abcdef", 6);
    velo_string slice = velo_string_substring(source, 2, 3);
    assert(slice.len == 3);
    assert(slice.data == source.data + 2);
    assert(memcmp(slice.data, "cde", 3) == 0);

    int64_t id = velo_string_intern(combining);
    assert(id >= 0);
    velo_string interned = velo_string_intern_lookup(id);
    assert(velo_string_eq(interned, combining));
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
    test_unicode();
    test_list();
    test_map();
    test_arc();
    return 0;
}
