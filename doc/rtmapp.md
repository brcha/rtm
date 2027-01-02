# The desktop app (rtmapp)

Reference for `rtmapp`'s look, fonts, icon, run-time libraries, file dialog and Android build. Its
conventions are in [`rtmapp/AGENTS.md`](../rtmapp/AGENTS.md).

## Look

`theme.rs` and the widgets define the palettes, spacing, radii, borders and shadows, in both
themes. The theme is the Settings dialog's Theme choice, stored as `theme` in
`config.toml` (`system`, `dark` or `light`; anything else counts as `system`). Follow system uses
the system's theme: winit reports it on Windows and macOS. On Linux, where winit reports none,
rtmapp reads `org.freedesktop.appearance` `color-scheme` from the XDG Settings portal and follows
its changes: dark when it is 1, light otherwise and when no portal answers. On Android the
system's setting is read at start and followed while the app runs.

- **Sizes:** header 50 px, sidebar 220 px, text input 37 px, list rows 46 px, dialog 500 px wide at
  most. The sidebar and dialog widths are set directly; the others follow from the paddings and
  font sizes.
- **Touch sizes:** in the phone interface every control has a hit area of at least 44 px each way,
  while its glyph and colours stay: the painted buttons grow around their glyph, text fields, tabs,
  list-of-open-files rows, menu entries and calendar rows are 44 px high, the title bar stays 50 px,
  a tab's close button is always drawn, and a tap on the blank part of a list row opens the editor. In a list row the arrow and the checkbox stand close together, so each is about 35 px wide.
  The docked sidebar's view settings scroll together with the tags. The page's margins, outside and
  inside its card, are 6 px, so the width goes to the items' text. Words inside an item's text
  keep the text's size. The window's size never turns these on.
- **Focus ring:** a 3 px translucent stroke painted outside the input's border.
- **Dialogs** are built by `theme::dialog` in `theme::dialog_frame` (the edit dialog's frame): as
  wide as they are said to be, or as the window leaves room for (8 px free on each side), and as
  tall as their contents, or as the window leaves room for (8 px free above and below), where
  they scroll. A dialog scrolls to the field Tab reaches, and again to the focused field when it
  gets less room, as when a phone's keyboard opens. The questions (Git or Pijul, outside
  changes, untracked, closing a tab) go through `theme::question`: a bold title, a muted
  explanation, and the buttons on the right with the main answer rightmost. Where the edit dialog
  is narrower than 452 px, its trash button and Move to stand in a row above Save and Cancel.
- **Sync spinner:** while a file is checked on open or synced, the title bar shows `theme::spinner`
  (16 px, white, on the header's dark fill in both themes) in place of a label; it is named
  "Checking…" or "Syncing…" for assistive technology, and the name shows on hover. A failed sync and
  "Not syncing: …" stay text: on the desktop in the title bar, cut to the room left and whole on
  hover; on a phone, which has no hover, whole on lines of their own below the title bar.
- **Exit overlay:** a close request with work outstanding (a pending save or commit, the last
  sync) is held back, and the window is shaded (black at 50 % opacity) with a 48 px spinner named
  "Exiting", "Saving and syncing…" in the dialog title font and, smaller, a hint that closing the
  window again exits without waiting for the sync. A file without a repository closes at once.
- **Narrow window:** below a width of 600 px (egui points, so the interface zoom counts) the sidebar
  starts hidden and opens over the list, from the title bar's button: a 220 px panel at the left,
  below the title bar and the update notice, with the rest of the window shaded. Choosing a view
  setting, a tag or Clear filter closes it, and so do Escape and a click outside it, the shaded
  button included; opening a dialog closes it too. The width alone decides, never the platform, and
  a narrow window never changes the saved `sidebar_hidden`. 360 px is the narrowest width the
  window supports. The title bar's menu, sidebar, Sync now and count buttons are never left out,
  and the update notice's text wraps.
- **Narrow title and open files:** below the same width, and in a window lower than 240 px, as a
  phone's in landscape with its keyboard open, there is no tab strip. A window that low also halves
  the space around and inside the page. A button at the right end of the title bar shows the number
  of open files, 0 included, and opens a dialog with one row per file: its name (selected for the
  shown one, red while it has an error), a ⋮ button with Rename tab and Archive Settings…, and a ×,
  which asks as a tab's does and then returns to the dialog. Below the rows are New File… and Load
  File…, or Files… where `mobile` is on, and Done; Escape, a click outside and widening the window
  close it too. A change of height alone neither closes it nor ends a tab rename: a phone's keyboard
  opens and closes with both. The title is the shown file's name, red while the file has an error.
  It gives way to the sync status, which counts with at most 120 px, but keeps 80 px, so beside a
  long status the status is cut shorter (its full text on hover). With no file open the title is
  "Rusty Todo.txt Manager", or "RTM" when that does not fit.
- **Item tree:** a sub-item's row starts 24 px further right per level (the checkbox and its gap),
  without connector lines, up to half the row's width. Every row leaves a 24 px column before its
  checkbox, also in a file without sub-items, so the list starts further right than in 0.1.x. The
  column holds the painted arrow of an item with sub-items in the list (down: shown, right:
  hidden), which puts a sub-item's arrow under its parent's checkbox. The arrow's accessible name
  carries the action ("Collapse …", "Expand …"), because egui does not respond to assistive
  technology's Expand and Collapse actions.
- **Item menu:** egui's context menu on a row, as on a tab, with Add sub-item, Make sub-item of…
  (on an open item), Make top-level item (only on an open sub-item: its `sub:` is set, whether or
  not its row is indented), Move to and Delete. The "Sub-item of …" line above the add row is
  muted 11.9 px text with the tab's close cross.
- **Text field menu:** a right click or a long press on any text field opens Cut, Copy and Paste
  (`theme::field_menu`); Cut and Copy are greyed out while nothing is selected. The selection
  survives the press that opens the menu, and the field keeps the focus while the menu is used, so
  a tab rename goes on and a phone's keyboard stays. On a date field the menu takes the
  calendar's place.
- **Picking a parent:** Make sub-item of… freezes the list. A line above the add row, in the
  same muted text and with the same cross ("Stop picking a parent"), reads "Click the new parent
  of …"; the add row is greyed out. The moved row has a tint (the accent colour at 12 %), the
  rows that cannot be the parent are dimmed (arrows and the sidebar still work), and the row that
  can be picked under the pointer is filled whole with the border colour at half strength, with
  the pointing hand.
- **Dragging a row:** the row of an open item is dragged onto the row of its new parent. No row is
  dragged while a parent is picked, in a file with broken links, under a dialog or once a touch
  screen was seen (egui's test: one touch event), and a done row never is. A press is a drag once
  it has moved more than 6 points, was held longer than 0.8 s or left its row (egui's rule); a
  shorter press that stays put is the click it always was. The list looks as while a parent is
  picked, without the line above the add row and without greying it, so no row shifts; the pointer
  is the grabbing hand. A release on a row that can take the item moves it; Escape, or a release
  anywhere else, ends the drag and changes nothing. "Sub-item of …" stays on during the drag and
  ends with a drop that moves an item. While the pointer is inside the list and within 24 px of
  its top or bottom edge, the list scrolls at 400 px per second (`list::EDGE_SCROLL_SPEED`), so a
  parent out of view can be reached.
- **Item text:** one `LayoutJob` per row (`list::row_job`), with per-span font, colour and
  strikethrough.
- **The calendar** popup has a dark theme, a Clear button, the week starting on the locale's first
  day, month arrows, the mouse wheel stepping the year and English names; its grid has no keyboard
  navigation. In a window too low for it, it scrolls. In the phone interface a date field opens no
  keyboard, so a date is picked; one can still be typed in the Line field, as `due:` or `t:`.
- **egui's limits:**
  - egui has no font weights: Inter Regular is the text face and SemiBold is the `bold` family
    (title, headings, priorities); labels are regular.
  - The ☐ and ☑ glyphs are missing from most fonts, so the list's checkboxes are painted, and so is
    the edit dialog's trash button (`theme::trash_button`, with an accessible name). The sidebar
    filters use egui's checkbox with a grey outline, and the dialog's priority a `ComboBox` styled
    like the text inputs.

## Fonts and licence

Inter 4.0 (`Inter-Regular.otf`, `Inter-SemiBold.otf`) is embedded with `include_bytes!`, from the
official `Inter-4.0.zip` release of github.com/rsms/inter, with `assets/fonts/Inter-LICENSE.txt`
(SIL Open Font License 1.1) next to it. The licence requires its text and the copyright notice to
accompany every redistributed copy, so installers and packages must ship `Inter-LICENSE.txt`. The
Nix package installs it under `share/licenses/rtmapp`, the deb and the AppImage under
`usr/share/doc/rtmapp/`, the MSI next to `rtmapp.exe`, and the macOS bundle in
`Contents/Resources/`.

## App icon

A page whose first line is ticked, on a Rust-orange rounded square (`#ce422b`; the tick box is the
done green `#28a745`). `assets/icons/rtmapp.svg` is the master; `rtmapp-small.svg` is a simplified
variant (no text lines, a larger tick) for 16 and 24 px, where the master's lines blur. Edit the
SVGs by hand and keep them plain (no Inkscape metadata); every other file in `assets/icons/` is
generated from them and keeps its name, because the Nix packages and the installers refer to those
names.

Regenerate after changing an SVG (from `rtmapp/assets/icons/`; `inkscape` is not in the dev shell):

```sh
t=$(mktemp -d)
for s in 16 24; do inkscape rtmapp-small.svg --export-type=png --export-width=$s --export-filename=$t/$s.png; done
for s in 32 48 64 128 256 512 1024; do inkscape rtmapp.svg --export-type=png --export-width=$s --export-filename=$t/$s.png; done
cp $t/16.png 16x16.png; cp $t/24.png 24x24.png; cp $t/32.png 32x32.png
cp $t/128.png 128x128.png; cp $t/256.png 128x128@2x.png; cp $t/512.png icon.png
nix shell nixpkgs#icoutils -c icotool -c -o icon.ico $t/16.png $t/24.png $t/32.png $t/48.png $t/64.png $t/128.png -r $t/256.png
nix shell nixpkgs#libicns -c png2icns icon.icns $t/16.png $t/32.png $t/128.png $t/256.png $t/512.png $t/1024.png
```

`icotool -r` stores the 256 px entry as PNG (ImageMagick writes it as an uncompressed bitmap, over
three times the size). The Nix packages install the PNGs as hicolor `rtmapp.png` from 16 to 512 px
and the master as `scalable/apps/rtmapp.svg`; the 16 and 24 px PNGs keep panels from scaling the
master down.

The window icon (title bar and taskbar on Windows and X11) is `128x128@2x.png`, embedded in
`desktop.rs`; a test checks that it decodes. Wayland compositors take the icon from the desktop entry
instead, and macOS (Finder, Dock) from the bundle, which carries `icon.icns` as
`Contents/Resources/rtmapp.icns`. Explorer and the taskbar take `rtmapp.exe`'s icon from its
resources: `build.rs` embeds `icon.ico` there (an installer can only set its shortcuts' icon). The
deb and the AppImage install the same icons and desktop entry as the Nix package; the MSI uses
`icon.ico` for its shortcuts and the Add/Remove Programs entry.

The Android launcher icon is an adaptive icon: the master's orange as the background colour and
`rtmapp/android/src/main/res/drawable/ic_launcher_foreground.xml` as the foreground, a vector
drawable written by hand from the master's shapes. It changes with the master.

## Run-time libraries (Linux)

The binary links no native libraries beyond glibc; it loads Wayland, xkbcommon, X11, GL, Vulkan,
fontconfig and libdbus with `dlopen`. The dev shell puts them on `LD_LIBRARY_PATH`, and the Nix
package on the binary's rpath (`eguiDeps` in `default.nix`, see
[Nix packaging](nix-packaging.md)).

The deb's `depends` and `suggests` and the RPM's `requires` and `suggests` (by soname) in
`rtmapp/Cargo.toml` follow this list. The Wayland entries were found by starting the app on Wayland
with reduced `LD_LIBRARY_PATH` sets and checking that it draws; the X11 list is what a full run
under XWayland loaded, not reduced further.

- **Wayland (required):** `libwayland-client.so.0` (without it winit fails with `NoWaylandLib`) and
  `libxkbcommon.so.0` (winit panics with `XKBNotFound`).
- **GPU (one of):** `libvulkan.so.1`, or `libEGL.so.1` plus `libwayland-egl.so.1` (without the
  latter the GL path panics). With neither, wgpu fails to create a surface. The driver itself comes
  with the system (Mesa).
- **Fonts (required by the deb):** `libfontconfig.so.1`. The UI starts and draws with the bundled
  Inter without it, but has no fallback for characters Inter lacks (CJK, emoji, many symbols).
- **Optional (Suggests):** the X11 set, used only without `WAYLAND_DISPLAY`: `libX11.so.6`,
  `libX11-xcb.so.1`, `libXcursor.so.1`, `libXi.so.6`, `libxkbcommon-x11.so.0`. GNOME is
  Wayland-only from Ubuntu 25.10 and Debian forky; X11 matters mainly for older or non-GNOME X
  sessions.
- **File dialog:** `libdbus-1.so.3` (required by the deb and the RPM; without it rfd falls back to
  `zenity`), and `xdg-desktop-portal` with a backend that implements
  `org.freedesktop.impl.portal.FileChooser`: gtk, gnome or kde on jammy. `xdg-desktop-portal-wlr`
  (and Hyprland's portal) has none, so wlroots desktops need gtk beside it. The dialog was not
  opened in those reduced runs.
- **Theme:** the Settings portal (`org.freedesktop.portal.Settings`) on the session bus, reached
  with zbus, without libdbus; without it the theme under Follow system is light.

## File dialog

`rfd` uses the `xdg-portal` backend on Linux, so a running `xdg-desktop-portal` with a FileChooser
backend (for example `-gtk` or `-kde`) is needed at run time. rfd reaches the portal through
`libdbus-1.so.3`, which it loads with `dlopen`. If libdbus or the portal fails, `rfd` tries
`zenity` and then returns `None`, which is also what a cancelled dialog returns, so the UI cannot
tell the two apart. The fallback is the `gtk3` feature
(`rfd = { version = "0.18", default-features = false, features = ["gtk3"] }`), which needs GTK 3 at
run time.

`rfd` logs both failures at `error` level, and `env_logger` prints them to stderr: run the app from
a terminal to see why "Load File" did nothing. A cancel logs nothing. `RUST_LOG=warn` (or `debug`)
shows more. Windows release builds have no console, so there the log is not visible; use a debug
build.

## Android

The app is a debug APK for 64-bit ARM, on NativeActivity and winit. Rust builds the library, and
a Gradle project in `rtmapp/android/` wraps it in the APK. Both commands run from the repository
root in the Android shell (`nix develop .#android`):

```sh
cargo ndk -t arm64-v8a --platform 30 -o rtmapp/android/src/main/jniLibs rustc -p rtmapp --lib --crate-type cdylib
gradle -p rtmapp/android assembleDebug
```

The APK is `rtmapp/android/build/outputs/apk/debug/rtm-debug.apk`. Gradle needs network access
and a writable `~/.gradle` on its first run (the plugin and Kotlin), and the debug keystore in
`~/.android`. The Android shell's SDK is read-only, so `build.gradle.kts` names exactly the
platform, build tools and NDK the shell holds. Debug builds install as `com.brcha.rtm.debug`,
named "rtm debug"; the release keeps `com.brcha.rtm` and "rtm".

- **App directory:** the one Android reports at start, `/data/user/0/<application id>/files`. It
  holds `config.toml` and `locks/`, `files/` for the local todo files and their archives,
  `repos/` for the clones of the repositories, `.gitconfig` for the commit identity and `creds/`
  for the sign-in store. Only `creds/` is made at start, on a phone with a screen lock, and
  `files/` appears with the first file: the first start shows "No file loaded." and a Files button.
- **Files:** the menu's "Files…", the tab strip's `+` (in a narrow window, the Files… button of the
  list of open files) and the start page's Files button open one dialog. It lists the `.txt` files
  of `files/`, opens one in a tab, and creates one by name:
  `.txt` is added when missing, a name with a path separator or a leading dot is refused, and
  nothing is ever replaced. `done.txt` and every `<name>.done.txt` are archives: never listed and
  never created as todo files. A file that is open has a Close button, which only closes its tab; a
  file with no tab has a Remove button, which asks first and then deletes the file and its archive
  for good.
- **Repositories:** each `[[repos]]` entry of `config.toml` (a `name` and a `url`) names a clone in
  `repos/<name>/`. Once there is one, the files above stand under "On this phone", and each
  repository follows under its name and address with the `.txt` files of its clone's top
  directory, by the same rules; a file is created there too. Such a file syncs as any file in a
  repository does. It has a Close button while it is open; without a tab, a Remove button asks
  first and then removes the file and its archive from the clone in one commit, which the sync
  that follows takes to the repository and every device that syncs with it. The repository keeps
  their history. A sync that fails leaves the removal committed for the next one.
- **Setting a repository up:** "Add repository…" in the Files dialog asks for an address and a
  name, which the address suggests, and clones in the background; closing the dialog does not stop
  the clone. A failed clone leaves nothing behind, and the form says why. The entry is written
  only after the clone succeeded. A repository that `config.toml` names but the app does not have,
  as after a restore, shows "Not on this phone" and "Set up again"; the file line of an open file
  of it says the same, naming the file `repository:file`.
- **Removing a repository:** "Remove repository" is offered while no file of the clone has a tab.
  The question says that the clone is deleted from this device and that the remote is not touched,
  and warns when the clone holds commits that were never pushed, or when that could not be checked.
  The removal runs under the write lock on the clone and then takes the entry out of
  `config.toml`.
- **Conflicts:** a sync that conflicts, or a repository found conflicted when a file opens, closes
  the files of that repository. The phone has no way to resolve a conflict: the file's line says
  that the changes on the device conflict with the ones in the repository, naming the file as
  `repository:file` since the phone cannot browse to the clone, and "Discard local
  changes…" stands under it. The question says that everything in the repository that was not
  synced is lost. The discard resets the clone to its remote branch as last fetched, without the
  network, and opens its files again; the remote is not touched, and a discard that fails says why.
  The desktop has the same button beside its advice to resolve the conflict by hand, for Git and
  for Pijul. A Pijul discard asks the remote which changes were never pushed, so it needs the
  network and a pijul with `push --dry-run`, which 1.0.0-beta.11 does not have.
- **Commit identity:** the default name and email are Git configuration, never in `config.toml`.
  On Android the app keeps it in `.gitconfig` in its directory, the only Git configuration it
  reads outside a clone; the first setup asks for the name and email and writes them there, and
  Settings changes them, from the next commit of every clone that uses the default. A later setup
  offers the default or another identity, and only the other one is written into the
  clone. A desktop build takes the default from Git's own configuration and never writes it.
- **Signing in:** over SSH (`ssh://` or `user@host:path`) the app uses its own key, one per
  installation, ECDSA on P-384. The setup form of such an address and the repository's "Access…"
  show the public key and "Copy key"; add it to the Git host with write access. Over HTTPS the app
  uses an access token with an optional user name, one per repository, entered in the setup form
  or under "Access…". A public repository needs none. No other kind of address signs in.
- **Host keys:** the first SSH connection to a host does not go through until its key is trusted.
  The app shows the key's fingerprint, to be compared with the one the host publishes, under
  "Trust and clone" in the setup form and "Trust this key" under "Access…". A host whose key has
  changed gets a warning and "Trust the new key".
- **Sign-in failures:** the setup form, "Access…" or the file's line, there after "Not synced:",
  says what stopped a sync:
  - "unlock needed": the lock is closed because the prompt was dismissed or could not be shown.
    The files stay usable, and "Sync now" asks again.
  - "set a screen lock on this phone": the app keeps no key or token on a phone without one.
  - "the remote refused the app's key": the public key is not registered at the Git host.
  - "the remote asks for a token" or "refused the token": none is saved, or the saved one is
    wrong, expired or lacks the rights.
  - "the host key of … is not trusted yet" or "has changed": see above.
  - "the server's certificate could not be verified": the app has no way to accept it.
  - "the phone's key failed": the Keystore or the prompt raised the error that follows.
- **The lock:** what is secret in `creds/` is encrypted under a data key, and that key under an
  RSA key in the Android Keystore which needs the phone's fingerprint, PIN or pattern. It can be
  used for 5 minutes after any of them, the phone's own unlock included. The app first tries with
  no prompt. Android's prompt appears only for the first sync of a run that needs the lock, for
  "Sync now" and for a setup action. Once open, the lock stays open until the process ends. After
  a dismissed prompt no timed sync asks again. On Android 15 and later the key is also refused
  while the phone is locked. Removing the screen lock destroys the Keystore key: once there is a
  screen lock again, the app says so and makes a new SSH key, which has to be added to the Git
  host, and the tokens have to be entered again. The trusted host keys stay. The Keystore work is
  in `Lock.kt`, which answers through the native function `Java_com_brcha_rtm_Lock_done`.
- **Sign-in store:** `creds/` holds `key` (the data key as the Keystore wrapped it), `ssh_key`
  (the private key, encrypted), `ssh_key.pub`, `known_hosts` (the trusted host keys) and
  `tokens/`, one encrypted file per repository.
- **Clipboard:** the text field menu reaches Android's clipboard through two methods of the
  activity, `clipboardText` and `setClipboardText`, because egui-winit's clipboard on Android is
  its own. Android shows its own notice when the app pastes.
- **Keyboard:** NativeActivity has no view that edits text, and a keyboard then shows the rows it
  keeps for unknown input, such as a number row. `KeyboardTarget` holds the focus and declares a
  text field. It hands what the keyboard composes or commits on as key events, one character at a
  time, and `MainActivity` keeps the keyboard closed at start.
- **Leaving the app:** Home, the app switcher, the screen lock and another app in front pause the
  activity. The app then writes and commits the changes still pending and queues one sync of each
  repository with a remote. `onPause` holds Android for that, through the native function
  `Java_com_brcha_rtm_Leave_pause`, for at most 400 ms, because the app's frames may stop once it
  returns. Changes that still wait then, behind a running sync for example, are written when the
  app's logic next runs, and are lost if the process ends first. A sync on leaving never asks for
  the lock: a repository that needs it while it is closed is not synced. No timed sync runs while
  the app is paused, because Android cuts a background app's network: one that came due runs when
  the activity resumes, which the app learns from `Java_com_brcha_rtm_Leave_resume`.
- **The process ends when the activity is destroyed.** winit never ends its event loop and cannot
  build a second one: when the process outlives the activity, the next start fails with "EventLoop
  can't be recreated" and the app runs on the first loop. `MainActivity.onDestroy` therefore ends
  the process, so every start is a new one. Before that, the native function
  `Java_com_brcha_rtm_Leave_finish` waits at most 5 s for the Git work that is running or queued.
  After a swipe-away Android ends the process itself, without that wait. Work cut either way loses
  nothing that was written: a commit not pushed waits for the next sync; a change saved but not
  committed is asked about when the file is next opened; a save is atomic, so the file is the old
  or the new one; and the next Git operation on a clone removes the lock files left behind and
  finishes a sync stopped between its writes. A change not yet written is lost.
- **Window insets:** the activity reports the system bars, the display cutout and the open
  keyboard through the native function `Java_com_brcha_rtm_Insets_set`; the app draws inside them
  and paints the bars, where the title bar's line runs on and a dialog's shade reaches.
- **Theme:** the activity reports a change of the night mode through the native function
  `Java_com_brcha_rtm_SystemTheme_set`, and the app tells the activity which theme it shows
  (`setBars`), so that the navigation bar's buttons contrast with it. Under a dialog in the light
  theme they can be faint on the shaded bar.
- **Outside changes:** where `mobile` is on, the open files are checked when the app regains the
  focus and not every 2 s as on the desktop, so the check draws no frames while the app idles.
- **Update notice:** as on the desktop; Download opens the release's page in the browser.
- **Backup:** `config.toml`, `files/` and `.gitconfig` only, for Android's backup and a device
  transfer. No backup holds `creds/` or `repos/`.
- **Log:** `adb logcat -s rtm`. It shows the app's directory at start, the update check's result a
  few seconds later, the code of each answer of the lock and how each sync ended (done, failed or
  conflict). On leaving it shows whether the app handled it, and when the activity is destroyed
  whether the Git work ended, each with the milliseconds waited.
- **Not supported** (where the UI differs from the desktop's, it goes through `App::mobile`):
  - Typing non-ASCII characters: only ASCII comes from the keyboard on NativeActivity. A paste
    brings any text.
  - Word suggestions and autocorrect: the keyboard is not given the field's text, and is asked for
    no suggestions.
  - Selection handles: a double tap selects a word.
  - Accepting a server certificate that cannot be verified, sending a token over anything but
    HTTPS, more than one SSH key per installation and importing a key.
  - Todo files outside the app's directory and the file dialogs: the Files dialog stands in.
  - The MCP server, the stderr logger, keyboard shortcuts, Quit and Pijul.
  - Staying open when Android recreates the activity, as after a change of the navigation mode:
    the app ends and the next start is a new one.

To try the repositories on the desktop, build the phone's interface and its Git backend, with a
scratch config. This backend has no HTTPS or SSH in a desktop build, so the addresses are local
paths:

```sh
XDG_CONFIG_HOME=/tmp/rtm-trial cargo run -p rtmapp --features force-mobile,linked
```

To put an existing todo file on a phone with a debug build (`run-as` needs a debuggable app), stop
the app and copy the file into `files/` of the app's directory, then start the app and open the
file under Files:

```sh
adb shell am force-stop com.brcha.rtm.debug
adb shell run-as com.brcha.rtm.debug mkdir -p files/files
adb shell "run-as com.brcha.rtm.debug sh -c 'cat > files/files/todo.txt'" < todo.txt
```
