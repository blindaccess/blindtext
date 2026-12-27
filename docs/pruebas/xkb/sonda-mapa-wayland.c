/* Sonda de prueba: obtiene un mapa por una conexión a GNOME privado. */
#define _POSIX_C_SOURCE 200809L
#include <wayland-client.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

struct Ensayo {
    struct wl_seat *asiento;
    struct wl_keyboard *teclado;
    FILE *salida;
    unsigned asientos;
    bool terminado;
    bool error;
};

static void recibir_mapa(void *datos, struct wl_keyboard *teclado,
                         uint32_t formato, int fd, uint32_t bytes)
{
    struct Ensayo *ensayo = datos;
    struct stat estado;
    (void)teclado;
    if (ensayo->terminado || formato != WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1 ||
        bytes < 2 || bytes > 1024 * 1024 || fstat(fd, &estado) != 0 ||
        estado.st_size < (off_t)bytes) {
        close(fd);
        ensayo->error = true;
        return;
    }
    void *mapa = mmap(NULL, bytes, PROT_READ, MAP_PRIVATE, fd, 0);
    close(fd);
    if (mapa == MAP_FAILED) {
        ensayo->error = true;
        return;
    }
    const char *texto = mapa;
    if (texto[bytes - 1] != '\0' || memchr(texto, '\0', bytes - 1) != NULL ||
        fwrite(texto, 1, bytes - 1, ensayo->salida) != bytes - 1) {
        ensayo->error = true;
    }
    munmap(mapa, bytes);
    ensayo->terminado = true;
} /* fin de recibir_mapa */

static void entrar(void *datos, struct wl_keyboard *teclado, uint32_t serie,
                   struct wl_surface *superficie, struct wl_array *teclas)
{
    (void)datos;
    (void)teclado;
    (void)serie;
    (void)superficie;
    (void)teclas;
}

static void salir(void *datos, struct wl_keyboard *teclado, uint32_t serie,
                  struct wl_surface *superficie)
{
    (void)datos;
    (void)teclado;
    (void)serie;
    (void)superficie;
}

static void tecla(void *datos, struct wl_keyboard *teclado, uint32_t serie,
                  uint32_t tiempo, uint32_t codigo, uint32_t estado)
{
    (void)datos;
    (void)teclado;
    (void)serie;
    (void)tiempo;
    (void)codigo;
    (void)estado;
}

static void modificadores(void *datos, struct wl_keyboard *teclado, uint32_t serie,
                         uint32_t deprimidos, uint32_t retenidos,
                         uint32_t bloqueados, uint32_t grupo)
{
    (void)datos;
    (void)teclado;
    (void)serie;
    (void)deprimidos;
    (void)retenidos;
    (void)bloqueados;
    (void)grupo;
}

static void repeticion(void *datos, struct wl_keyboard *teclado,
                       int32_t frecuencia, int32_t demora)
{
    (void)datos;
    (void)teclado;
    (void)frecuencia;
    (void)demora;
}

static const struct wl_keyboard_listener escucha_teclado = {
    .keymap = recibir_mapa, .enter = entrar, .leave = salir, .key = tecla,
    .modifiers = modificadores, .repeat_info = repeticion,
};

static void capacidades(void *datos, struct wl_seat *asiento, uint32_t capacidades)
{
    struct Ensayo *ensayo = datos;
    if ((capacidades & WL_SEAT_CAPABILITY_KEYBOARD) && !ensayo->teclado) {
        ensayo->teclado = wl_seat_get_keyboard(asiento);
        if (!ensayo->teclado || wl_keyboard_add_listener(ensayo->teclado,
                                                       &escucha_teclado, ensayo) != 0)
            ensayo->error = true;
    }
}

static void nombre_asiento(void *datos, struct wl_seat *asiento, const char *nombre)
{
    (void)datos;
    (void)asiento;
    (void)nombre;
}

static const struct wl_seat_listener escucha_asiento = {
    .capabilities = capacidades, .name = nombre_asiento,
};

static void global(void *datos, struct wl_registry *registro, uint32_t nombre,
                   const char *interfaz, uint32_t version)
{
    struct Ensayo *ensayo = datos;
    if (strcmp(interfaz, wl_seat_interface.name) != 0)
        return;
    ensayo->asientos++;
    if (ensayo->asientos != 1) {
        ensayo->error = true;
        return;
    }
    ensayo->asiento = wl_registry_bind(registro, nombre, &wl_seat_interface,
                                       version < 7 ? version : 7);
    if (!ensayo->asiento || wl_seat_add_listener(ensayo->asiento, &escucha_asiento,
                                                ensayo) != 0)
        ensayo->error = true;
} /* fin de global */

static void retirar_global(void *datos, struct wl_registry *registro, uint32_t nombre)
{
    (void)registro;
    (void)nombre;
    ((struct Ensayo *)datos)->error = true;
}

static const struct wl_registry_listener escucha_registro = {
    .global = global, .global_remove = retirar_global,
};

static bool sesion_privada(void)
{
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    const char *bus = getenv("DBUS_SESSION_BUS_ADDRESS");
    return runtime && strstr(runtime, "/blindtext-sesion-monitor-teclado.") &&
           bus && *bus && !getenv("WAYLAND_SOCKET");
}

int main(int argc, char **argv)
{
    if (argc != 2 || !sesion_privada())
        return 2;
    struct Ensayo ensayo = {0};
    ensayo.salida = fopen(argv[1], "wx");
    if (!ensayo.salida)
        return 3;
    struct wl_display *pantalla = wl_display_connect(NULL);
    struct wl_registry *registro = pantalla ? wl_display_get_registry(pantalla) : NULL;
    if (!registro || wl_registry_add_listener(registro, &escucha_registro, &ensayo) != 0)
        ensayo.error = true;
    for (unsigned paso = 0; paso < 6 && !ensayo.error && !ensayo.terminado; paso++) {
        if (wl_display_roundtrip(pantalla) < 0)
            ensayo.error = true;
    }
    if (ensayo.teclado)
        wl_keyboard_destroy(ensayo.teclado);
    if (ensayo.asiento)
        wl_seat_destroy(ensayo.asiento);
    if (registro)
        wl_registry_destroy(registro);
    if (pantalla)
        wl_display_disconnect(pantalla);
    if (fclose(ensayo.salida) != 0)
        ensayo.error = true;
    if (ensayo.error || !ensayo.terminado || ensayo.asientos != 1) {
        unlink(argv[1]);
        return 4;
    }
    puts("mapa Wayland xkb_v1 recibido sin superficie; grupo global no acreditado");
    return 0;
} /* fin de main */
