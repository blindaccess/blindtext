# Checks with real programs

Each check opens a private session without sound, starts a real program, sends keys and keeps what the
reader says. They need Linux with GNOME, PipeWire, Firefox, Chromium, Thunderbird and LibreOffice.

```bash
bash scripts/acceptance/run.sh target/release/blindtext /tmp/checks
```

- [checks.txt](checks.txt) has the name, the script and the arguments of each check.
- A third argument chooses some of them: `mail`, `firefox`, `^password`.
- Each check leaves `NAME.txt` with the phrases, and `results.txt` has the exit code of all.
- [lib/judge.py](lib/judge.py) compares the phrases with the steps and with the recorded sound. Its own tests
  are in [acceptance-judges-tests.py](../acceptance-judges-tests.py).
- An exit code of 0 says that the check ended and what it looks at was right. Read the phrases too.

The folder `reader` also has checks that run apart: a slow browser, the menu of Cinnamon, two keyboards,
an installation that fails and an uninstallation. Each one says what it needs in its first lines.

[vm.sh](../vm/vm.sh) copies the committed tree to a test machine and runs the whole gate there. It needs
`BLINDTEXT_VM=user@host`.
