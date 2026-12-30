# Linux and Steam Deck

The x86-64 packages use the native game. You need your own supported ROM and, for the
remastered graphics, the separate `hd-pack.zip`. Neither is in the download.

## First play

Use Desktop Mode on a handheld for the first launch so the system file picker can open.
Choose one package. The Flatpak and AppImage have separate saves by default.

- **AppImage** — Make `dbz-ssd-recompiled-linux-x86_64.AppImage` executable in its file
  properties, then open it. Keep it in a folder where it can stay if you add it to Steam.
  If FUSE is unavailable, run it with `--appimage-extract-and-run`.
- **Flatpak** — Open `dbz-ssd-recompiled-linux-x86_64.flatpak` in the software centre or
  run `flatpak install --user ./dbz-ssd-recompiled-linux-x86_64.flatpak`. Start **DBZ Super
  Saiya Densetsu Recompiled** from the applications menu. The bundle needs the Freedesktop
  runtime and Flatpak 1.15.6 or later for controller access. To update from another bundle,
  run the install command again with `--or-update`.

Select your unzipped English v1.02 ROM, or Japanese Rev 1 and then the translation patch.
Choose **Enhanced** for Remastered and pick `hd-pack.zip` as it is. **Classic** needs
only the ROM. The next launch remembers your choice. To change it, launch with
`--setup mode`. Use `--setup pack` to replace the art.

The game downloads nothing. The Flatpak asks for the display, sound and controllers, and
for neither your files nor the network: it gets the files you pick from the system's file
picker. Flatpak itself fetches the Freedesktop runtime from Flathub if you have none.

## Add to Steam

In the desktop Steam client, choose **Games → Add a Non-Steam Game**. Select the installed
Flatpak from the list or browse to the executable AppImage. Keep the compatibility tool
off. For a manual Flatpak shortcut in native Steam, set the target to `/usr/bin/flatpak`
and the launch options to `run io.github.jackrushante.DBZSSDRecompiled`.

If Steam reports that it cannot mount the AppImage, put
`APPIMAGE_EXTRACT_AND_RUN=1 %command%` in its launch options. This also works inside
Steam Linux Runtime 3 (sniper) and 4, which may have no `fusermount`.

If you started Gamescope with `--expose-wayland` and the Flatpak closes after you
choose a mode, try `flatpak run --nosocket=wayland io.github.jackrushante.DBZSSDRecompiled`.
For the manual Steam shortcut above, put `--nosocket=wayland` after `run`. This uses
XWayland for that launch only. Default Gamescope needs no change.

Use Steam Input's Gamepad template. Setup uses the bottom button to confirm. On a Deck
that is A, but the game starts with the SNES layout, where B confirms.

In Remastered, open **Options → Controls**, set **Device** to **Gamepad** and press
Up from **Device** to reach **Profile** beside **Screenshot**. Switch profiles with
the current confirm button. With the default bindings, press the right face button
(B or Circle) to go from **SNES** to **Xbox / Deck**. To reach **PlayStation**, confirm
again with the bottom button (A or Cross). Each profile remembers its own changes.
All connected controllers use the selected profile.

| Profile | Confirm | Back | Game's X | Data packs on the title screen (game's Y) |
| --- | --- | --- | --- | --- |
| SNES (default, Deck labels) | B | A | Y | X |
| Xbox / Deck | A | B | X | Y |
| PlayStation | Cross | Circle | Square | Triangle |

In **Options → Video → Aspect**, choose **16:9** for more scenery on maps and in
flight. Battles and rooms keep their proportions with black bars at the sides.
**16:9 Fill** stretches those scenes horizontally. At 1280 × 800, expect about
40 pixels of black above and below either widescreen view.

On a dedicated Wayland system with no keyboard, the game may never receive keyboard
focus. If the controller connects but buttons do nothing, try launching the AppImage
with `SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS=1 %command%` in Steam. This also lets the
game respond while another window has focus.

## Keep your saves

| Package | Data directory |
| --- | --- |
| AppImage or native build | `$XDG_DATA_HOME/dbz-ssd-recompiled` (normally `~/.local/share/dbz-ssd-recompiled`) |
| Flatpak | `~/.var/app/io.github.jackrushante.DBZSSDRecompiled/data/dbz-ssd-recompiled` |

Each package sees only its own directory, and neither moves anything by itself. To switch,
close the game and back up both. Move the destination directory aside if the game has made
one, then copy the whole directory you played to its place. This keeps the ROM cache,
converted art, chapters, saves, states and settings together. Replacing the application
leaves them in place.

Older builds made from source kept `dbz-ssd-recompiled` in the folder they were started
in. While its own data directory has no saves, the AppImage or a native build says so at
its start when it finds such a folder with saves in the folder it was started from, beside
the AppImage or beside the program. Elsewhere, and always with the Flatpak, which cannot
look outside its sandbox, find that folder yourself and copy what is in it into the data
directory above.

## Build the packages

`bash tools/linux/build-in-container.sh` builds both in `dist/` with Docker (or
`ENGINE=podman`), without a privileged container. The container images are pinned by
digest, Debian's packages by the state of its archive at one moment, the AppImage tool and
runtime by their hashes and the Freedesktop runtime by its commits (`tools/linux/pins.sh`,
`tools/linux/Containerfile`). The program is built on Debian 11: the AppImage needs glibc
2.30 or newer, which Steam Linux Runtime 3 has.

To build on your own system instead, use an x86-64 Linux host with Rust (the pinned
toolchain), CMake, a C/C++ toolchain, pkg-config, Python 3, AppStream and ImageMagick. Install the SDL build dependencies for Wayland,
X11, D-Bus, input and sound. On Debian these include `libwayland-dev`, `wayland-protocols`,
`libxkbcommon-dev`, `libdecor-0-dev`, `libx11-dev`, `libxext-dev`, `libxrandr-dev`,
`libxcursor-dev`, `libxi-dev`, `libxfixes-dev`, `libxss-dev`, `libxtst-dev`,
`libdbus-1-dev`, `libudev-dev`, `libpulse-dev` and `libasound2-dev`.

The script builds one release executable with the locked dependencies and stages
only the game, launcher, symbols, desktop files and licences. Build on a system whose
glibc is no newer than the oldest system you want to support. The Flatpak runtime
must also be able to run the executable.

- For AppImage, set `APPIMAGETOOL` to the executable
  [appimagetool](https://github.com/AppImage/appimagetool/releases) and `APPIMAGE_RUNTIME`
  to the local [runtime-x86_64](https://github.com/AppImage/type2-runtime/releases), the
  files named in `tools/linux/pins.sh`: the script checks their hashes.
- For Flatpak, install the CLI, the AppStream Compose add-on (`appstream-compose`
  on Debian) and the matching SDK and platform from Flathub with
  `flatpak install flathub org.freedesktop.Sdk//26.08 org.freedesktop.Platform//26.08`.

From the repository root run `bash tools/build-linux.sh` for both formats in `dist/`.
Use `bash tools/build-linux.sh appimage` or `bash tools/build-linux.sh flatpak` for one.
An optional second argument names the output directory.
