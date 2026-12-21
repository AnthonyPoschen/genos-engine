#include "../src/x11_shim.c"
#include <assert.h>

int main(void) {
    struct GenosX11 win = {.xi_on = 1, .pointer_locked = 1};
    unsigned char mask = 3;
    double accelerated[] = {4, -3};
    double unaccelerated[] = {0.25, -0.125};
    XIRawEvent event = {
        .valuators = {.mask_len = 1, .mask = &mask, .values = accelerated},
        .raw_values = unaccelerated,
    };
    note_raw(&win, &event);
    assert(win.mouse_dx == 0.25 && win.mouse_dy == -0.125);
    mask = 2;
    note_raw(&win, &event);
    assert(win.mouse_dx == 0.25 && win.mouse_dy == 0.125);
    return 0;
}
