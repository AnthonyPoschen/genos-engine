/* Exercise the same listener registered with the compositor. */
#include "../src/wayland_shim.c"
#include <assert.h>
#include <linux/input-event-codes.h>
#include <sys/socket.h>

int main(void) {
    struct GenosWindow win = {0};
    struct wl_array empty = {0};
    keyboard_listener.enter(&win, NULL, 0, NULL, &empty);
    keyboard_listener.key(&win, NULL, 0, 0, KEY_LEFTCTRL, WL_KEYBOARD_KEY_STATE_PRESSED);
    keyboard_listener.key(&win, NULL, 0, 0, KEY_RIGHTSHIFT, WL_KEYBOARD_KEY_STATE_PRESSED);
    keyboard_listener.key(&win, NULL, 0, 0, KEY_W, WL_KEYBOARD_KEY_STATE_PRESSED);
    assert(win.keys_down[KEY_LEFTCTRL] && win.keys_down[KEY_RIGHTSHIFT] && win.key_w);

    /* Releasing the shortcut in a different window sends us no key-up. */
    keyboard_listener.leave(&win, NULL, 0, NULL);
    assert(!win.focused && !win.keys_down[KEY_LEFTCTRL] && !win.key_w);
    keyboard_listener.enter(&win, NULL, 0, NULL, &empty);
    assert(win.focused && !win.keys_down[KEY_LEFTCTRL] && !win.keys_down[KEY_RIGHTSHIFT]);

    /* The compositor reports a different set of keys held on re-entry. */
    uint32_t held[] = {KEY_RIGHTCTRL, KEY_LEFTSHIFT, KEY_A};
    struct wl_array keys = {.size = sizeof(held), .data = held};
    keyboard_listener.leave(&win, NULL, 0, NULL);
    keyboard_listener.enter(&win, NULL, 0, NULL, &keys);
    assert(win.keys_down[KEY_RIGHTCTRL] && win.keys_down[KEY_LEFTSHIFT]);
    assert(win.key_a && win.keys_down[KEY_A] && !win.key_w);
    keyboard_listener.key(&win, NULL, 0, 0, KEY_RIGHTCTRL, WL_KEYBOARD_KEY_STATE_RELEASED);
    assert(!win.keys_down[KEY_RIGHTCTRL] && win.keys_down[KEY_LEFTSHIFT]);

    int sockets[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM, 0, sockets) == 0);
    win.display = wl_display_connect_to_fd(sockets[0]);
    assert(win.display);
    struct GenosPump frame = {0};
    win.pointer_locked = 1;
    relative_listener.relative_motion(&win, NULL, 0, 0,
        wl_fixed_from_int(4), wl_fixed_from_int(-3),
        wl_fixed_from_double(0.25), wl_fixed_from_double(-0.125));
    genos_wayland_pump(&win, &frame);
    assert(frame.mouse_dx == 0.25 && frame.mouse_dy == -0.125);
    genos_wayland_pump(&win, &frame);
    assert(frame.mouse_dx == 0 && frame.mouse_dy == 0);

    close(sockets[1]);
    genos_wayland_pump(&win, &frame);
    assert(frame.closing);
    wl_display_disconnect(win.display);
    return 0;
}
