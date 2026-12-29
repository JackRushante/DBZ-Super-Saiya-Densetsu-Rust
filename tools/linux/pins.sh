# What tools/build-linux.sh takes from outside the repository, by version and hash. The container images and the
# state of Debian's archive are in tools/linux/Containerfile.
APPIMAGETOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
APPIMAGE_RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
APPIMAGE_RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
# Debian 11 has no libdecor. SDL needs its headers to draw window frames where the desktop draws none; the player's
# own copy of the library is loaded at run time, and none is put in the packages.
LIBDECOR_URL=https://gitlab.freedesktop.org/-/project/18349/uploads/eaf9a38b227a6e4997b5cb8fc3b8c830/libdecor-0.2.5.tar.xz
LIBDECOR_SHA256=7fd50f780a4fee90a03f7b2c09055033e488654cbaff4a0c4bbae616bac9cd1c
# The Freedesktop runtime the Flatpak is made against, and its two commits on Flathub.
FLATPAK_RUNTIME=26.08
FLATPAK_PLATFORM_COMMIT=55c0997eecae4eeeb6701b6f95c830388eee17280bb4d9e48f5e50368200188b
FLATPAK_SDK_COMMIT=70c90e913d4355dc4295e354e5ea9e163317782fbbf9795ece52f96079637dce
