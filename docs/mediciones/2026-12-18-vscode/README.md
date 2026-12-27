# VS Code cursor movement in 100,000 lines

Debian 13.8 ran VS Code 1.150.0 on native Wayland. VM 201 used the
reference allocation. The release reader SHA-256 was
10d3f2cf497f6444d9e98b5d7753a4ed23f8affe5b05e17dd2520a3f4ba8c547.
The subsequent glossary correction and test module rename did not
change production code.

Set EDITOR_LARGE_FILE=1 and run test-editor.sh
under the VM lock with the worktree, empty output directory, insert
or caps, and the release executable. After Find closes the driver
waits for speech to finish, then sends twelve Down keys two seconds
apart near the start of the file. The analyzer
checks the twelve spoken destinations and rejects overlap. The first
Insert attempt overlapped focus speech. Both archived runs used the
longer eleven-second wait.

- Insert had a median of 21.84 ms and a maximum of 34.93 ms.
- Caps Lock had a median of 17.10 ms and a maximum of 28.71 ms.

These are key-to-first-PCM intervals on a private sink after loading.
They do not cover file opening or random seeks. The code editor role
was absent from the large-file focus logs. The short-file runs cover
that announcement. Both large-file runs read all twelve destinations.
The guest returned to eight cores with no CPU limit before verification.
