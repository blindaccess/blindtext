# Toolkit and desktop behavior on Debian

These observations come from the Debian 13 fixtures. Their evidence
records provider versions and reader speech for both modifiers.

| Provider | Observed behavior | BlindText handling and evidence |
| --- | --- | --- |
| GTK 3 | Bounded text ranges are truncated. A parent can claim focus while its entry keeps keyboard focus. Information bars and embedded alerts can become visible without taking focus. | Walk text by line, keep the focused GTK child and read the notices in the focused application. Review and focus and alerts. |
| GTK 4 | Events omit the requested properties. Introspection omits scroll method results. TextView rejects GrabFocus and SetCaretOffset. | Use the GTK GetAll property path. Adapter and requests and introspection. |
| GTK 4 with `GTK_A11Y=accesskit` | Debian builds GTK without AccessKit. The value turns accessibility off. | Leave the variable unset. Check. |
| Qt 6 | Events omit the requested properties. Down selects the next action in a native menu and Enter invokes it. | Include the dialog title when the focus batch first resolves the editor. Query required properties individually and announce the selected menu item. Adapter and menu. |
| WebKitGTK | Both profiles read both links, selection and a heading. | Keep early focus until sender registration for up to 250 ms. Document fixture. |
| GNOME Shell | The switcher publishes selection before Alt is released. The overview and calendar have separate accessible controls. | Announce each selected window and follow the overview search and calendar controls. Switcher and desktop controls. |
| KWin | The switcher exposes the selected window as a named focused list item. | Announce the item before the switcher closes. The fixture exercised KWin in a private session. Switcher. |
| GNOME Settings | The Accessibility panel exposes its menu visibility checkbox and category buttons. | Follow keyboard focus through the settings panel. Settings. |
| Nautilus and Dolphin | Nautilus exposes files as table cells. Dolphin uses a multi-selection list with file details. | Home and End announce both fixture files in each application. File managers. |
| GNOME Text Editor | The editor exposes a text object and publishes caret movements between lines. | Speak the three fixture lines with normal editor navigation. Editors. |
| Kate | The foreground fixture needs `--block` to stay attached during startup. The Qt editor then exposes editable multiline text. | Move by line and exit with either modifier. Kate. |
| GTK file chooser portal | The GTK backend 1.15.3 reports response 2 when Escape closes its windows. | Follow focus into both file dialogs and back to the invoking application. Dialog tests. |

Sway, Hyprland and Xfce sessions were tested in the Debian guest
(keyboard). It has no
Niri, COSMIC or MATE session, and their differences still need a graphical
test.
