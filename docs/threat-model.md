# BlindText desktop threat model

This review covers the Linux user session and the distribution paths
tested on Debian. The primary assets are private input and documents,
trustworthy speech, working keyboard access and the ability to recover
speech without sight. An unexpected loss of speech can leave the user
unable to recover a session independently.

The model assumes the kernel, desktop session manager and bus broker
enforce their configured policies. It does not assume that every
application on the desktop is trustworthy. A compromised administrator
or a process able to replace the reader binary is outside the protection
provided by the reader itself.

## Data flows and remaining risks

- **Keyboard and focus.** The desktop delivers shortcuts and AT-SPI
  providers supply roles, labels, changes and document content.
  Providers can send stale, inconsistent or sensitive data. A password
  label can be useful while the value must remain private. The
  GTK test checks echo.
  The password audit
  covers storage, diagnostics and browser fields. Providers can expose
  secrets under public roles or labels. Never capture real secrets.
- **Device permissions.** The optional [udev rule](../recursos/udev/90-blindtext-input.rules)
  grants the group keyboard read and virtual input write access.
  Every process with those group permissions shares the exposure.
  Restrict membership and avoid installing the rule where the desktop
  keyboard monitor is sufficient. Device access across seats and
  session changes remains a separate concern.
- **Session clients.** A client allowed to contact the reader can
  inject misleading speech, reload preferences or stop the reader.
  The caller review
  describes the broker boundary. The API limits message size and
  outstanding requests. It does not identify the speaker to the user.
  Never treat spoken instructions alone as proof of origin.
- **Speech and logs.** Speech goes to the selected audio sink and
  may be overheard or recorded. Check the output device before
  reading sensitive material. The default journal
  retains no phrases. Explicit diagnostics and test captures can
  include private text. Inspect them before sharing a report.
- **Service isolation.** The user unit
  restricts socket creation and privilege gains. Local IPC remains
  available. Another service could relay data. A direct process
  launch does not inherit the unit's restrictions. Recovery after
  a crash is distinct from an intentional quit.
- **Voice installation.** Downloads and local model files feed
  native code. The installer checks
  reject unexpected content or revisions. A matching digest cannot
  establish the safety of a pinned release. Locally replaced models
  and native libraries require separate checks. Keep the existing
  voice available until a replacement has been verified.

## Review triggers

Revisit this model when adding a control method, changing the bus
policy, expanding device access, changing what gets logged, accepting
a new model format or running before login. Test denial and recovery
with both reader modifiers. Keep a working fallback reader available
during desktop access changes. The login screen and user switching
still require their own authenticated session evidence.
