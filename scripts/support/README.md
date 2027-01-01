# Support for the kwin tests

- `inject-kwin.c` is a test client of its own, limited to the throwaway socket of the wrapper. It is not installed with the reader. It needs libwayland-client, a C compiler and wayland-scanner.
- `fake-input.xml` is an unchanged copy of the [official KDE protocol](https://raw.githubusercontent.com/KDE/plasma-wayland-protocols/master/src/protocols/fake-input.xml), downloaded on 2026-11-03, with SHA-256 89f4ada4a1f09168a4528f47c0495e3f89dc2a25e8b23f4539ed3f5110eff708. The XML keeps its original LGPL-2.1-or-later license and the copyright of Martin Gräßlin.
- The wrapper makes the bindings and the program in a private runtime, which is deleted when the session ends. They are neither productive Rust sources nor a D-Bus interface of the generator. Do not copy the implementation of the kwin server.
