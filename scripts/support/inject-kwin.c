#define _XOPEN_SOURCE 700
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <ctype.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include <wayland-client.h>
#include "fake-input-client-protocol.h"

struct context {
    struct wl_registry *registration;
    struct wl_seat *seat;
    struct wl_keyboard *keyboard;
    struct org_kde_kwin_fake_input *input_entry;
    uint32_t name_seat;
    uint32_t name_input;
    uint32_t version_input;
    int repetition_received;
    int32_t delay_repetition;
    int32_t rate_repetition;
};

static void keyboard_keymap(void *data, struct wl_keyboard *keyboard,
                           uint32_t value_format, int32_t fd, uint32_t extent) {
    (void)data; (void)keyboard; (void)value_format; (void)extent;
    close(fd);
}
static void keyboard_enter(void *data, struct wl_keyboard *keyboard,
                          uint32_t serial, struct wl_surface *surface,
                          struct wl_array *keycaps) {
    (void)data; (void)keyboard; (void)serial; (void)surface; (void)keycaps;
}
static void keyboard_leave(void *data, struct wl_keyboard *keyboard,
                          uint32_t serial, struct wl_surface *surface) {
    (void)data; (void)keyboard; (void)serial; (void)surface;
}
static void keyboard_key(void *data, struct wl_keyboard *keyboard,
                        uint32_t serial, uint32_t time_elapsed, uint32_t source_code,
                        uint32_t current_status) {
    (void)data; (void)keyboard; (void)serial; (void)time_elapsed;
    (void)source_code; (void)current_status;
}
static void keyboard_modifiers(void *data, struct wl_keyboard *keyboard,
                              uint32_t serial, uint32_t keys_held_down,
                              uint32_t latched, uint32_t blocked_items,
                              uint32_t object_group) {
    (void)data; (void)keyboard; (void)serial; (void)keys_held_down;
    (void)latched; (void)blocked_items; (void)object_group;
}
static void keyboard_repeat(void *data, struct wl_keyboard *keyboard,
                           int32_t rate, int32_t wait_delay) {
    struct context *ctx = data;
    (void)keyboard;
    ctx->delay_repetition = wait_delay;
    ctx->rate_repetition = rate;
    ctx->repetition_received = 1;
}
static const struct wl_keyboard_listener listener_keyboard = {
    keyboard_keymap, keyboard_enter, keyboard_leave, keyboard_key,
    keyboard_modifiers, keyboard_repeat
};
static void seat_capabilities(void *data, struct wl_seat *seat,
                                uint32_t capabilities) {
    struct context *ctx = data;
    if ((capabilities & WL_SEAT_CAPABILITY_KEYBOARD) && !ctx->keyboard) {
        ctx->keyboard = wl_seat_get_keyboard(seat);
        if (!ctx->keyboard || wl_keyboard_add_listener(ctx->keyboard,
                                                       &listener_keyboard, ctx) < 0) {
            fprintf(stderr, "the wayland keyboard could not be registered\n");
        }
    }
}
static void seat_name(void *data, struct wl_seat *seat,
                           const char *object_name) {
    (void)data; (void)seat; (void)object_name;
}
static const struct wl_seat_listener listener_seat = {
    seat_capabilities, seat_name
};
static void global(void *data, struct wl_registry *registration, uint32_t object_name,
                   const char *interface, uint32_t version) {
    struct context *ctx = data;
    if (strcmp(interface, "org_kde_kwin_fake_input") == 0) {
        ctx->name_input = object_name;
        ctx->version_input = version;
    } else if (strcmp(interface, "wl_seat") == 0 && version >= 4) {
        ctx->name_seat = object_name;
    }
    (void)registration;
}
static void global_removed(void *data, struct wl_registry *registration,
                           uint32_t object_name) {
    (void)data; (void)registration; (void)object_name;
}
static const struct wl_registry_listener listener_record = {
    global, global_removed
};
static int validate_environment(const char *socket) {
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    char canonical[PATH_MAX], anticipated[PATH_MAX];
    struct stat project_data, data_parent, data_socket;
    if (!runtime || getenv("WAYLAND_SOCKET") != NULL ||
        getenv("BLINDTEXT_KWIN_PRIVADO") == NULL ||
        strcmp(getenv("BLINDTEXT_KWIN_PRIVADO"), "1") != 0 ||
        socket[0] != '/' || !realpath(runtime, canonical)) return -1;
    const char *base = strrchr(canonical, '/');
    if (!base || strcmp(base + 1, "runtime") != 0) return -1;
    char parent_node[PATH_MAX];
    size_t length = (size_t)(base - canonical);
    if (length == 0 || length >= sizeof parent_node) return -1;
    memcpy(parent_node, canonical, length);
    parent_node[length] = '\0';
    const char *object_name = strrchr(parent_node, '/');
    object_name = object_name ? object_name + 1 : parent_node;
    const char name_prefix[] = "blindtext-sesion-monitor-teclado.";
    if (strncmp(object_name, name_prefix, sizeof name_prefix - 1) != 0 ||
        object_name[sizeof name_prefix - 1] == '\0') return -1;
    if (snprintf(anticipated, sizeof anticipated, "%s/blindtext-kwin", canonical) >=
        (int)sizeof anticipated || strcmp(socket, anticipated) != 0) return -1;
    if (stat(parent_node, &data_parent) < 0 || !S_ISDIR(data_parent.st_mode) ||
        data_parent.st_uid != geteuid() || (data_parent.st_mode & 077) != 0 ||
        lstat(anticipated, &data_socket) < 0 || !S_ISSOCK(data_socket.st_mode) ||
        data_socket.st_uid != geteuid() || (data_socket.st_mode & 077) != 0)
        return -1;
    if (stat(canonical, &project_data) < 0 || !S_ISDIR(project_data.st_mode) ||
        project_data.st_uid != geteuid() || (project_data.st_mode & 077) != 0) return -1;
    return 0;
}
static int read_command(char *text_line, uint32_t *source_code, uint32_t *current_status) {
    char *startup_state = text_line, *end_point;
    while (isspace((unsigned char)*startup_state)) ++startup_state;
    if (!isdigit((unsigned char)*startup_state)) return -1;
    errno = 0;
    unsigned long c = strtoul(startup_state, &end_point, 10);
    if (errno || end_point == startup_state || !isspace((unsigned char)*end_point)) return -1;
    startup_state = end_point;
    while (isspace((unsigned char)*startup_state)) ++startup_state;
    if (!isdigit((unsigned char)*startup_state)) return -1;
    errno = 0;
    unsigned long e = strtoul(startup_state, &end_point, 10);
    if (errno || end_point == startup_state || c > UINT32_MAX || e > 1 ||
        (c != 1 && c != 30 && c != 48 && c != 58 && c != 110)) return -1;
    while (isspace((unsigned char)*end_point)) ++end_point;
    if (*end_point != '\0') return -1;
    *source_code = (uint32_t)c;
    *current_status = (uint32_t)e;
    return 0;
}

int main(int argc, char **argv) {
    struct context ctx = {0};
    struct wl_display *display = NULL;
    char text_line[128];
    int outcome = 1;
    if (argc != 2 || validate_environment(argv[1]) < 0) {
        fprintf(stderr, "usage: inject_kwin /runtime/blindtext-kwin\n");
        return 2;
    }
    display = wl_display_connect(argv[1]);
    if (!display) { perror("wl_display_connect"); goto end_point; }
    ctx.registration = wl_display_get_registry(display);
    if (!ctx.registration || wl_registry_add_listener(ctx.registration,
                                                   &listener_record, &ctx) < 0 ||
        wl_display_roundtrip(display) < 0) goto end_point;
    if (!ctx.name_input || ctx.version_input < 4 || !ctx.name_seat) {
        fprintf(stderr, "the globals fake input or seat are missing or not compatible\n");
        goto end_point;
    }
    uint32_t version = ctx.version_input < 5 ? ctx.version_input : 5;
    ctx.input_entry = wl_registry_bind(ctx.registration, ctx.name_input,
        &org_kde_kwin_fake_input_interface, version);
    ctx.seat = wl_registry_bind(ctx.registration, ctx.name_seat,
                                   &wl_seat_interface, 4);
    if (!ctx.input_entry || !ctx.seat ||
        wl_seat_add_listener(ctx.seat, &listener_seat, &ctx) < 0) goto end_point;
    org_kde_kwin_fake_input_authenticate(ctx.input_entry, "blindtext", "prueba privada");
    if (wl_display_roundtrip(display) < 0 || !ctx.keyboard ||
        wl_display_roundtrip(display) < 0 || !ctx.repetition_received) {
        fprintf(stderr, "the authentication or the repeat information is not complete\n");
        goto end_point;
    }
    printf("preparado retardo %d tasa %d\n", ctx.delay_repetition,
           ctx.rate_repetition);
    fflush(stdout);
    for (;;) {
        if (!fgets(text_line, sizeof text_line, stdin)) {
            if (feof(stdin)) { outcome = 0; break; }
            perror("lectura de comando"); goto end_point;
        }
        size_t read_values = strlen(text_line);
        if (read_values == 0 || text_line[read_values - 1] != '\n') {
            fprintf(stderr, "command without an end of line\n"); goto end_point;
        }
        uint32_t source_code, current_status;
        if (read_command(text_line, &source_code, &current_status) < 0) {
            fprintf(stderr, "invalid command\n"); goto end_point;
        }
        org_kde_kwin_fake_input_keyboard_key(ctx.input_entry, source_code, current_status);
        if (wl_display_roundtrip(display) < 0) {
            fprintf(stderr, "the wayland event could not be confirmed\n"); goto end_point;
        }
        printf("inyectado %u %u\n", source_code, current_status);
        fflush(stdout);
    }
end_point:
    if (ctx.keyboard) wl_keyboard_destroy(ctx.keyboard);
    if (ctx.seat) wl_seat_destroy(ctx.seat);
    if (ctx.input_entry && ctx.version_input >= 5) {
        org_kde_kwin_fake_input_destroy(ctx.input_entry);
        if (display) (void)wl_display_flush(display);
    } else if (ctx.input_entry) {
        wl_proxy_destroy((struct wl_proxy *)ctx.input_entry);
    }
    if (ctx.registration) wl_registry_destroy(ctx.registration);
    if (display) wl_display_disconnect(display);
    return outcome;
}
