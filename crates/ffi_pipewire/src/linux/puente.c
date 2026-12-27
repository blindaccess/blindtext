/* Linux: firmas pthread y valores se contrastan con pthread.c de las sondas.
 * No incluye headers libc para permitir el check cruzado sin sysroot.
 * Esta unidad no enlaza PipeWire; el binario final resuelve pthread en libc. */
extern int pthread_setcancelstate(int state, int *oldstate);
#define CANCEL_DISABLE 1

struct bridge_process {
    void (*procedure)(void *);
    int failure;
};
_Static_assert(sizeof(void *) == 8, "requiere punteros de 64 bits");
_Static_assert(sizeof(int) == 4, "requiere int de 32 bits");
_Static_assert(__builtin_offsetof(struct bridge_process, failure) == 8, "layout del puente");
_Static_assert(__atomic_always_lock_free(sizeof(int), 0), "atomic int debe ser lock-free");

/* Rust conserva el contexto estable hasta después del join y destroy. */
void blindtext_bridge_process(void *userdata)
{
    struct bridge_process *bridge = userdata;
    int current_status;
    int outcome = pthread_setcancelstate(CANCEL_DISABLE, &current_status);
    if (outcome != 0) {
        __atomic_store_n(&bridge->failure, outcome, __ATOMIC_RELEASE);
        return;
    }
    bridge->procedure(userdata);
    /* Una cancelación pendiente se ejecuta tras la vuelta de Rust. */
    (void)pthread_setcancelstate(current_status, (void *)0);
}
