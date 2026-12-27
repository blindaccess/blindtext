// Compares ways to receive D-Bus sized messages from a Unix socket.
// Build: cc -O2 -pthread receive.c -o receive
// Use: receive poll|epoll|uring MESSAGES BURST PAUSE_US
#define _GNU_SOURCE
#include <errno.h>
#include <linux/io_uring.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

enum { SIZE = 400, CONTROL = 128, BUFFERS = 256, BUFFER = 4096, ENTRIES = 8 };

static int sockets[2], messages, burst, pause_us, received;
static long *delays;
static long calls;

static long now(void) {
  struct timespec time;
  clock_gettime(CLOCK_MONOTONIC, &time);
  return time.tv_sec * 1000000000L + time.tv_nsec;
}

static void check(long result, const char *name) {
  if (result < 0) { perror(name); exit(1); }
}

// Send bursts of messages that carry their departure time.
static void *send_all(void *unused) {
  char message[SIZE] = {0};
  for (int sent = 0; sent < messages; sent++) {
    if (sent % burst == 0) usleep(pause_us);
    long departure = now();
    memcpy(message, &departure, sizeof departure);
    check(send(sockets[1], message, SIZE, 0), "send");
  }
  return unused;
}

static void record(const char *message) {
  long departure;
  memcpy(&departure, message, sizeof departure);
  delays[received++] = now() - departure;
}

// A stream joins and splits messages, so rebuild them as the reader does.
static void consume(const char *data, size_t size) {
  static char partial[SIZE];
  static size_t kept;
  while (size > 0) {
    size_t part = SIZE - kept < size ? SIZE - kept : size;
    memcpy(partial + kept, data, part);
    kept += part; data += part; size -= part;
    if (kept == SIZE) { record(partial); kept = 0; }
  }
}

// Drain the socket without blocking, with room for descriptors.
static void drain(void) {
  for (;;) {
    char data[BUFFER], control[CONTROL];
    struct iovec part = {data, BUFFER};
    struct msghdr header = {.msg_iov = &part, .msg_iovlen = 1,
                            .msg_control = control, .msg_controllen = CONTROL};
    calls++;
    ssize_t size = recvmsg(sockets[0], &header, MSG_DONTWAIT | MSG_CMSG_CLOEXEC);
    if (size < 0 && errno == EAGAIN) return;
    check(size, "recvmsg");
    consume(data, size);
  }
}

static void with_poll(void) {
  struct pollfd descriptor = {sockets[0], POLLIN, 0};
  while (received < messages) { calls++; check(poll(&descriptor, 1, -1), "poll"); drain(); }
}

static void with_epoll(void) {
  int set = epoll_create1(EPOLL_CLOEXEC);
  struct epoll_event event = {.events = EPOLLIN};
  check(epoll_ctl(set, EPOLL_CTL_ADD, sockets[0], &event), "epoll_ctl");
  while (received < messages) { calls++; check(epoll_wait(set, &event, 1, -1), "epoll_wait"); drain(); }
}

// Multishot recvmsg into a ring of provided buffers.
static void with_uring(void) {
  struct io_uring_params setup = {.flags = IORING_SETUP_SINGLE_ISSUER | IORING_SETUP_DEFER_TASKRUN |
                                           IORING_SETUP_CQSIZE, .cq_entries = 2 * BUFFERS};
  int ring = syscall(__NR_io_uring_setup, ENTRIES, &setup);
  check(ring, "io_uring_setup");
  size_t length = setup.cq_off.cqes + setup.cq_entries * sizeof(struct io_uring_cqe);
  size_t other = setup.sq_off.array + setup.sq_entries * sizeof(unsigned);
  char *shared = mmap(0, length > other ? length : other, PROT_READ | PROT_WRITE,
                      MAP_SHARED | MAP_POPULATE, ring, IORING_OFF_SQ_RING);
  struct io_uring_sqe *entries = mmap(0, setup.sq_entries * sizeof *entries, PROT_READ | PROT_WRITE,
                                      MAP_SHARED | MAP_POPULATE, ring, IORING_OFF_SQES);
  if (shared == MAP_FAILED || entries == MAP_FAILED) check(-1, "mmap");
  struct io_uring_buf_ring *pool = mmap(0, BUFFERS * sizeof(struct io_uring_buf),
      PROT_READ | PROT_WRITE, MAP_ANONYMOUS | MAP_PRIVATE, -1, 0);
  struct io_uring_buf_reg registration = {.ring_addr = (unsigned long)pool, .ring_entries = BUFFERS};
  check(syscall(__NR_io_uring_register, ring, IORING_REGISTER_PBUF_RING, &registration, 1), "pbuf");
  static char areas[BUFFERS][BUFFER];
  unsigned short tail = 0;
  for (int index = 0; index < BUFFERS; index++, tail++)
    pool->bufs[index] = (struct io_uring_buf){(unsigned long)areas[index], BUFFER, index, 0};
  __atomic_store_n(&pool->tail, tail, __ATOMIC_RELEASE);
  struct msghdr header = {.msg_controllen = CONTROL};
  unsigned *queue_tail = (unsigned *)(shared + setup.sq_off.tail);
  unsigned *array = (unsigned *)(shared + setup.sq_off.array);
  unsigned *head = (unsigned *)(shared + setup.cq_off.head);
  unsigned *ready = (unsigned *)(shared + setup.cq_off.tail);
  struct io_uring_cqe *completions = (struct io_uring_cqe *)(shared + setup.cq_off.cqes);
  int armed = 0;
  while (received < messages) {
    if (!armed) {
      unsigned position = *queue_tail & (setup.sq_entries - 1);
      entries[position] = (struct io_uring_sqe){.opcode = IORING_OP_RECVMSG, .fd = sockets[0],
          .addr = (unsigned long)&header, .len = 1, .ioprio = IORING_RECV_MULTISHOT,
          .flags = IOSQE_BUFFER_SELECT, .msg_flags = MSG_CMSG_CLOEXEC};
      array[position] = position;
      __atomic_store_n(queue_tail, *queue_tail + 1, __ATOMIC_RELEASE);
    }
    calls++;
    check(syscall(__NR_io_uring_enter, ring, !armed, 1, IORING_ENTER_GETEVENTS, 0, 0), "enter");
    armed = 1;
    unsigned next = *head;
    for (; next != __atomic_load_n(ready, __ATOMIC_ACQUIRE); next++) {
      struct io_uring_cqe *done = &completions[next & (setup.cq_entries - 1)];
      if (!(done->flags & IORING_CQE_F_MORE)) armed = 0;
      if (done->res == -ENOBUFS) continue;
      if (done->res < 0) errno = -done->res;
      check(done->res, "multishot");
      unsigned id = done->flags >> IORING_CQE_BUFFER_SHIFT;
      struct io_uring_recvmsg_out *result = (struct io_uring_recvmsg_out *)areas[id];
      consume(areas[id] + sizeof *result + CONTROL, result->payloadlen);
      pool->bufs[tail & (BUFFERS - 1)] = (struct io_uring_buf){(unsigned long)areas[id], BUFFER, id, 0};
      __atomic_store_n(&pool->tail, ++tail, __ATOMIC_RELEASE);
    }
    __atomic_store_n(head, next, __ATOMIC_RELEASE);
  }
}

static int order(const void *left, const void *right) {
  long a = *(const long *)left, b = *(const long *)right;
  return (a > b) - (a < b);
}

int main(int count, char **options) {
  if (count != 5) return 2;
  messages = atoi(options[2]); burst = atoi(options[3]); pause_us = atoi(options[4]);
  delays = calloc(messages, sizeof *delays);
  check(socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sockets), "socketpair");
  pthread_t sender;
  pthread_create(&sender, 0, send_all, 0);
  if (!strcmp(options[1], "uring")) with_uring();
  else if (!strcmp(options[1], "epoll")) with_epoll();
  else with_poll();
  struct rusage use;
  getrusage(RUSAGE_THREAD, &use);
  pthread_join(sender, 0);
  qsort(delays, messages, sizeof *delays, order);
  long cpu = (use.ru_utime.tv_sec + use.ru_stime.tv_sec) * 1000000L + use.ru_utime.tv_usec + use.ru_stime.tv_usec;
  printf("%s burst=%d p50=%.1f p95=%.1f p99=%.1f us cpu=%.2f us/message calls=%.2f/message\n",
         options[1], burst, delays[messages / 2] / 1e3, delays[messages * 95 / 100] / 1e3,
         delays[messages * 99 / 100] / 1e3, (double)cpu / messages, (double)calls / messages);
}
