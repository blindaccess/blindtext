BlindText screen reader for GNOME

Use the package built for your distribution. The supported releases are
Debian 13, Ubuntu 26.04, Fedora 45 and Arch Linux. The one for
Debian 13 also works in Ubuntu 26.04 and Linux Mint 27. In Cinnamon
the installer adds your user to the group blindtext, which can read
the keyboard, and the computer has to be restarted at the end. It also
adds the extension blindtext-menu, so that the menu of Cinnamon tells
every program, also the ones already visited.

Installation

1. Open a terminal in the unpacked package.
2. Run ./instalar.sh as your desktop user.
3. Read the progress and recovery instructions, then press Enter when
   prompted. The installer may ask for your password to install missing
   packages through your distribution's package manager. If your system
   uses PulseAudio, as Debian with Xfce does, it offers to put PipeWire in
   its place: with both of them the reader may be left without a voice.
   PipeWire stays when the reader is removed.

The installer picks the executable for your processor. eSpeak is the
default voice. GNOME starts BlindText with your session when screen
reading is enabled. Super+Alt+S toggles the configured reader.

Keyboard and browsing

Hold Insert as the reader modifier. To use Caps Lock, run:

  blindtext config set screen-reader-key bloqueo-mayusculas
  systemctl --user reload blindtext

Caps Lock then needs two quick presses to turn on or off. Reader+F8 tells
how it is.

Use the value ambas to accept both modifiers. On an inactive service,
run systemctl --user start blindtext after saving your preference.

- Reader+Tab describes the current focus.
- Reader+Down reads from your position.
- Reader+Q quits the reader. Start the service again when needed.

Use Tab and Shift+Tab to move between controls. In a web document,
Reader+Space toggles browse mode and focus mode. In browse mode, H
moves to the next heading, K moves to the next link, and Shift reverses
the direction. Switch to focus mode to type into a form or send a
shortcut to the application. See SHORTCUTS.txt for the default bindings.

Moving from Orca

Run blindtext config import-orca to import the default Orca profile.
Add the internal profile ID to select another profile. This command
copies the keyboard layout, capitalization marker, indentation and
read-on-load settings. It needs an Orca version that stores profiles
in GSettings. It saves the settings without restarting the reader.

Keep your preferred desktop or laptop modifier by setting
screen-reader-key to insert or bloqueo-mayusculas. In BlindText,
Reader+Tab performs Where Am I, Reader+Down reads continuously, and
Reader+R opens flat review. Start with these commands and use the
mode-specific list in SHORTCUTS.txt for navigation and review.

A short tone in a web page tells that the keys changed their use, for
example when Tab enters a field. To hear words instead, or nothing, use
blindtext config set web-mode-notice with palabra or nada.

Set voice, echo and capitals with blindtext config set. Use
blindtext config list to see the available values, then reload the
service. The Orca rescue command remains available while you try
the new setup.

Browsers and editors

The installer enables application accessibility for Firefox and adjusts
the screen reader settings for VS Code and its open builds. The service
uses Orca compatibility mode for Chromium. If an already open browser
stays silent, close it and open it again so it can start with accessibility
enabled.

Preferences and speech

Run blindtext config show to read your current preferences.
Run blindtext config list to list available settings and values.
After saving a preference with blindtext config set, reload the active
service. For example:

  blindtext config set maximum-pause-ms 80
  systemctl --user reload blindtext

The speech-rate preference sets the speed of the voice in words per
minute, from 80 to 450. The default is 175.

Other voices

To add a voice, leave its file in the BlindText folder of your home
folder, without unpacking it, and press Insert+0. Each press goes to
the next voice, and that voice says its name. After the last one comes
eSpeak again. An RHVoice voice is one .zip file, and its language is
another one: only Spanish is included. Piper voices are two files, .onnx
and .onnx.json. If a voice lacks something, the reader says what and
goes on with the one that you had. With the system in English, BlindText
already speaks English with eSpeak, and nothing has to be downloaded.

Recovering speech

If BlindText stops speaking, try systemctl --user restart blindtext.
Read the service status and failure log with:

  systemctl --user status blindtext
  journalctl --user -u blindtext -n 40

To bring up Orca directly from the desktop, press Alt+F2, enter
orca --replace and press Enter. BlindText yields keyboard control to
Orca. Use ./desinstalar.sh from the unpacked package to remove
BlindText and restore the previous GNOME and editor settings. If Orca
was on before, BlindText is removed only once Orca speaks again. To
remove it anyway, use ./desinstalar.sh --forzar.

Debian GDM login screen

For speech before signing in, Debian 13 users can enable the optional
system greeter installation from this archive:

  sudo ./install-greeter.sh enable

The login screen then speaks from the next start. Super+Alt+S turns the
reader off and on there. A failed reader starts the native Orca fallback. To restore the
original GDM configuration, run:

  sudo ./install-greeter.sh disable

Disable the greeter before enabling it again from an upgraded archive.
The change takes effect on the next GDM login screen.

Linux Mint login screen

On Linux Mint the installer also prepares the screen where the password
is typed when the computer starts, and asks for the password to do it.
The reader says whose password it is and never says its letters. If the
password is wrong, it says the field again. The uninstaller leaves that
screen as it was.

SDDM and greetd login screens

For speech on an SDDM or greetd login screen, run:

  sudo ./login-screens/install-login-reader.sh enable

SDDM then uses a login form that announces its user name, password,
session and login controls. With greetd, also put this before the
greeter command in /etc/greetd/config.toml, for example with gtkgreet:

  command = "/usr/local/libexec/blindtext-login/login-reader.sh cage -s -- gtkgreet"

The reader stops when you sign in, so your session starts its own. The
reader shortcuts are not available on these screens. Move with Tab. To
restore the original login screen, undo that greetd change and run:

  sudo ./login-screens/install-login-reader.sh disable
