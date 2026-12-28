# Known provider quirks

These have been confirmed on Debian. Check here before assuming a reader bug.

## Browsers

- Firefox ESR on Wayland answers `-1` to every geometry call (`GetExtents`, `GetRangeExtents`). Flat review reads without geometry in that case.
- Chromium 156 may render the accessibility WebUI checkboxes before it populates them. The fixture waits for native and web accessibility before reading the screen reader flag.
- Firefox and Chromium send `TextChanged` with the detail `insert/system` or `delete/system`. Compare only the part before the slash.
- Firefox does not publish the page's text objects in its cache. To check an object the mirror does not know, load it with the non-blocking focus batch (`start_batch_focus`).
- The text of a web container has one U+FFFC per embedded object. Resolve each one with `Hypertext.GetLink` and `GetObject` (`start_link_object`). Chromium also counts loose text as children, so the child index does not match.
- Chromium publishes `role="suggestion"`, `<ins>` and `<del>` as a section and puts the ARIA role in `xml-roles`. The mirror turns them into suggestion, inserted text and deleted text.
- LibreOffice Writer has an object for each paragraph, also inside a cell, and the focus goes there with the cursor. It sends the end of the old place with the offset `-1`. When a dialog closes it gives the focus only to the root pane, until the cursor moves.
- After a letter is typed, Thunderbird tells a new selection and still answers for a few milliseconds that nothing is selected, that its range is empty or that its paragraph has nothing selected. An answer without the change that was told is asked again (`selection_text/pending.rs`).
- LibreOffice Writer sends about 843 KB in `GetItems`. The session buffer is 1 MiB (decision 0104).

## GTK and others

- GTK3 cuts `Text.GetBoundedRanges` short, so the review walks lines with GTK.
- GTK4 4.18.6 and Qt 6.8.2 send no event properties, even when `RegisterEvent` asks for `Name`, `Description` and `Parent`. GNOME Shell sent none either (capture).
- GTK4 answers `NOT_SUPPORTED` to `Component.GrabFocus` and to `Text.SetCaretOffset` in a TextView.
- at-spi2-atk answers `TableCell.GetRowColumnSpan` with the signature `(iiii)`, without the boolean.
- The cells of a GTK3 TreeView are transient and do not stay in the mirror.
- A Wayland compositor tells the active group of the keyboard only to the window that has the focus. The reader's own keyboard starts in the first group there, and follows the keys that change it. On X11 the server tells it.
- Firefox does not announce a `role="status"` that is added with its text already inside. Chromium does.
- GNOME on Wayland only sends window Activate and Deactivate. Raise, Lower, uUshade, mouse and modifier events need X11 (probe).
- Chromium exposes the text of list items and table cells in both the parent and its direct static-text children. Flat review takes the parent text once.
- After Firefox inserts a node, its index can match an older sibling's cached index. A complete `GetChildren` reply restores the sibling order before the Collection fallback runs.
- Firefox can leave the loaded web root stale in the mirror. Refresh its states before discovering the page summary.
- Chromium can send `LoadComplete` for a new document before its focus and root are known to the mirror.
- While a page loads, Firefox answers `GetAttributes` without the ones of ARIA, such as `current` or `haspopup`, and sends no event when it has them. They are asked again the first time that an object has the focus (`gecko.rs`).
- Firefox may enter the desktop some milliseconds before it serves its cache, and answers `GetItems` with `UnknownMethod`. It is asked again (`deferred_cache.rs`). Without its cache the reader does not know that it is Firefox.
- Firefox computes positions from the first time that somebody asks for one. For about a millisecond `GetExtents` answers `-1, -1, -1, -1` and `GetStringAtOffset` gives several blocks as one line. The review insists (`awakening.rs`).
- Firefox tells `SelectionChanged` in its tab list some 5 ms before it creates a new tab, and `GetSelectedChild` answers the null object until then. The owner is asked again (`choice.rs`).
- Firefox and Chromium can rebuild AT-SPI object paths on history return. Firefox exposes the address as `Document.GetAttributeValue("DocURL")`, and Chromium uses `"URI"`.
- Chromium can expose an iframe document's title at its embedded object marker. Flat review announces the title with the frame boundary when the frame has children.
- Firefox returned `;;` in the localized action-name field of a roleless tile. Chromium returned empty labels. Both published `click` through `Action.GetName`.
- Chromium's visited bit was available through `Accessible.GetState` after history return. The private fixture observed no visited-state change event before the structural list.
- GTK3 can send two positive focus signals for one button after Tab.
  The latency analyzer groups signals by object path inside the key window.

- Debian's standalone `notification-daemon` creates an accessible alert window containing separate title and body labels.
- VS Code 1.150 emits line severity as `TextChanged` on a polite atomic section with class `monaco-status`. F8 emits full diagnostic text and another severity update. The same provider events sometimes reached the reader without speech (capture).

- Debian GDM uses a separate session bus from `/run/user/<uid>/bus`. The native conditional greeter entry can launch BlindText directly within the real GNOME Shell bus, while PipeWire uses the greeter account runtime directory.
- SDDM runs its greeter under a user manager on `/run/user/<uid>/bus`. Importing `SddmComponents` without an alias replaces Qt Quick Controls' `Button` and `ComboBox` and SDDM silently falls back to its embedded theme.
- `BLINDTEXT_REGISTRAR_DICHOS` is written when the reader exits. Read it after stopping the reader; a missing file while it runs does not mean silence.
- Thunar publishes no files in its icon and compact views: the focus is an empty panel. Only the list with details can be read.
- A list of GTK 3 gives the focus to one cell of the selected row, which may have no name or only the size of a file. Tell the whole row. A cell with an icon and a text has one more cell for each.
- Qt emits no focus event for a control that already had the focus when the application registered on AT-SPI. Search the active window instead of waiting.
- PipeWire 1.4.2's client on Debian 13 logged "acquired realtime priority" while its thread stayed `TS` and RealtimeKit received nothing. Check the thread with `ps`, not the log.
- GNOME opens the activities overview after an unattended login. A window started then is visible but unfocused until Escape.
- ONNX Runtime 1.31.1 loads `onnxruntime-ep-openvino` 1.9.0. An unknown option or broken `load_config` JSON makes the session fail instead of being ignored.
- Mutter 48.7 never forgets a grabbed modifier released after repeating, and then grabs every key (decision 0111). A group-writable `/usr`, as in the live acceptance image, makes the reader distrust GNOME and run without its keys.
