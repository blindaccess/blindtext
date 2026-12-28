"""Give orders to the virtual keyboard through its pipe, without waiting for ever."""

import errno
import os
import select
import time

LIMIT_S = 5.0


# Open the pipe once the keyboard reads it. One that has ended would never come.
def open_writer(fifo: str, limit: float) -> int:
    while True:
        try:
            return os.open(fifo, os.O_WRONLY | os.O_NONBLOCK)
        except OSError as error:
            if error.errno != errno.ENXIO or time.monotonic() >= limit:
                raise
            time.sleep(0.01)


# Write one order whole. A keyboard that does not read it is an error.
def send_order(fifo: str, order: str, seconds: float = LIMIT_S) -> None:
    limit = time.monotonic() + seconds
    descriptor = open_writer(fifo, limit)
    try:
        pending = (order + "\n").encode()
        while pending:
            remaining = limit - time.monotonic()
            if remaining <= 0 or not select.select([], [descriptor], [], remaining)[1]:
                raise TimeoutError("the virtual keyboard does not read its orders")
            pending = pending[os.write(descriptor, pending) :]
    finally:
        os.close(descriptor)
