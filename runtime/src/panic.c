/* Panics and allocation failures. */
#include "velo_rt.h"

#include <stdio.h>
#include <stdlib.h>

void velo_out_of_memory(void) {
    fprintf(stderr, "runtime error: out of memory\n");
    exit(1);
}

void velo_panic_div_zero(void) {
    fprintf(stderr, "runtime error: division by zero\n");
    exit(1);
}

void velo_panic_nil_unwrap(void) {
    fprintf(stderr,
            "runtime error: unexpectedly found nil while unwrapping an Optional value\n");
    exit(1);
}

void velo_panic_bad_cast(void) {
    fprintf(stderr, "runtime error: invalid class cast\n");
    exit(1);
}

void velo_panic_overflow(void) {
    fprintf(stderr, "runtime error: arithmetic overflow\n");
    exit(1);
}
