"""Read and replace files that somebody else may have changed for a link or a pipe."""

import os
import stat
import tempfile
from pathlib import Path


def read_plain(path: Path, limit: int) -> bytes:
    """The whole file, if it is one of up to `limit` bytes. A pipe does not make it wait."""
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NONBLOCK), "rb") as source:
        if not stat.S_ISREG(os.fstat(source.fileno()).st_mode):
            raise OSError(f"{path} is not a file")
        data = source.read(limit + 1)
    if len(data) > limit:
        raise OSError(f"{path} has more than {limit} bytes")
    return data


def replace_together(contents: dict[Path, bytes], limit: int) -> None:
    """Change every file or none. A link is not followed, because it leads to a file of others."""
    before = {}
    for path in contents:
        if path.is_symlink():
            raise OSError(f"{path} is a link")
        before[path] = read_plain(path, limit) if path.exists() else None
    folder = next(iter(contents)).parent
    with tempfile.TemporaryDirectory(dir=folder, prefix=".replace.") as temporary:
        ready = {}
        for number, (path, data) in enumerate(contents.items()):
            ready[path] = Path(temporary) / str(number)
            ready[path].write_bytes(data)
            ready[path].chmod(path.stat().st_mode & 0o777 if path.exists() else 0o644)
        done = []
        try:
            for path, new in ready.items():
                new.replace(path)
                done.append(path)
        except OSError:
            for path in done:
                old = before[path]
                if old is None:
                    path.unlink()
                else:
                    path.write_bytes(old)
            raise
