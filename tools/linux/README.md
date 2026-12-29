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

## Add to Steam

In the desktop Steam client, choose **Games → Add a Non-Steam Game**. Select the installed
Flatpak from the list or browse to the executable AppImage. Keep the compatibility tool
off. For a manual Flatpak shortcut in native Steam, set the target to `/usr/bin/flatpak`
and the launch options to `run io.github.jackrushante.DBZSSDRecompiled`.

If Steam reports that it cannot mount the AppImage, put
`APPIMAGE_EXTRACT_AND_RUN=1 %command%` in its launch options. This also works inside
Steam Linux Runtime 3 (sniper) and 4, which may have no `fusermount`.

Use Steam Input's Gamepad template. The setup screens use the bottom button to confirm.
In the game the buttons follow **SNES positions**. On a Deck, B confirms, A goes back,
X opens **Data packs** on the title screen and Y is the game's X button. Change bindings
in **Options → Controls**. In **Options → Video**, 16:9 expands the map. At 1280 × 800
the widescreen picture fits between 40-pixel margins above and below. Some scenes have
art only in the middle.

On a dedicated Wayland system with no keyboard, the game may never receive keyboard
focus. If the controller connects but buttons do nothing, try launching the AppImage
with `SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS=1 %command%` in Steam. This also lets the
game respond while another window has focus.

## Keep your saves

| Package | Data directory |
| --- | --- |
| AppImage or native build | `$XDG_DATA_HOME/dbz-ssd-recompiled` (normally `~/.local/share/dbz-ssd-recompiled`) |
| Flatpak | `~/.var/app/io.github.jackrushante.DBZSSDRecompiled/data/dbz-ssd-recompiled` |

To switch, close the game and back up both directories. Copy the **contents** of the
one you played into an empty destination. This keeps the ROM cache, converted art,
chapters, saves, states and settings together. Replacing the application leaves them
in place. Older native builds kept `dbz-ssd-recompiled` in the folder they started in.

## Build the packages

Use an x86-64 Linux host with Rust (the pinned toolchain), CMake, a C/C++ toolchain,
pkg-config, Python 3, AppStream and ImageMagick. Install the SDL build dependencies for Wayland,
X11, D-Bus, input and sound. On Debian these include `libwayland-dev`, `wayland-protocols`,
`libxkbcommon-dev`, `libdecor-0-dev`, `libx11-dev`, `libxext-dev`, `libxrandr-dev`,
`libxcursor-dev`, `libxi-dev`, `libxfixes-dev`, `libxss-dev`, `libdbus-1-dev`,
`libudev-dev`, `libpulse-dev` and `libasound2-dev`.

The script builds one release executable with the locked dependencies and stages
only the game, launcher, symbols, desktop files and licences. Build on a system whose
glibc is no newer than the oldest system you want to support. The Flatpak runtime
must also be able to run the executable.

- For AppImage, set `APPIMAGETOOL` to the executable
  [appimagetool](https://github.com/AppImage/appimagetool/releases) and `APPIMAGE_RUNTIME`
  to the local [runtime-x86_64](https://github.com/AppImage/type2-runtime/releases).
- For Flatpak, install the CLI, the AppStream Compose add-on (`appstream-compose`
  on Debian) and the matching SDK and platform from Flathub with
  `flatpak install flathub org.freedesktop.Sdk//26.08 org.freedesktop.Platform//26.08`.

From the repository root run `tools/build-linux.sh` for both formats in `dist/`.
Use `tools/build-linux.sh appimage` or `tools/build-linux.sh flatpak` for one.
An optional second argument names the output directory.
