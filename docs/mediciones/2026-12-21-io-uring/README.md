# io_uring against epoll for receiving messages

Date: 2026-12-22. Point `f02.034`. Decision
[0112](../../decisiones/0112-keep-epoll.md).

[receive.c](receive.c) receives messages of 400 bytes from a Unix stream
socket, with room for file descriptors like the D-Bus connection of the
reader. It compares `poll`, level-triggered `epoll` with `recvmsg` until
the socket is empty, and `io_uring` with one multishot `recvmsg` and a
ring of 256 buffers.

[measure.sh](measure.sh) alternates the methods for three rounds: 3,000
single messages, and 64,000 messages in bursts of 64. It ran in VM 201 at
the reference allocation (four virtual CPUs, a limit of two) with Linux
6.12. All rounds.

Single messages, range of the three rounds:

- `epoll`: 7.2 to 10.4 µs of processor per message, p99 of 163 to 165 µs.
- `io_uring`: 7.2 to 10.4 µs of processor, p99 of 161 to 174 µs.

Bursts of 64:

- `epoll`: 0.47 to 0.49 µs of processor, p99 of 154 to 167 µs.
- `io_uring`: 0.48 to 0.51 µs of processor, p99 of 150 to 174 µs.

`io_uring` makes a third of the system calls for single messages, but it
saves no processor time and its p99 is not better. Waking the thread
costs more than the calls.

The median of single messages depends on whether the virtual CPU was
asleep. A physical processor could change these times.

A first run with eight virtual CPUs and no limit
led to the same conclusion.
