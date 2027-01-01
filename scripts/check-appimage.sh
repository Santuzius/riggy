#!/usr/bin/env bash
# Starts the AppImage's programs in bare containers of other distributions: the core through the AppImage itself, the view without a window, the speech server, and the program that connects with a VPN.
#   scripts/check-appimage.sh temp/release/Riggy-X.Y.Z-x86_64.AppImage
set -euo pipefail
file="$1"

# Runs in the container. The AppImage is piped in instead of mounted, with bytes 8-10 blanked: a host that starts AppImages through binfmt_misc (NixOS) would otherwise hand the file to a program the container lacks.
inside='
set -e
cd /tmp && cat >a && printf "\0\0\0" | dd of=a bs=1 seek=8 conv=notrunc 2>/dev/null && chmod +x a
./a --appimage-extract-and-run --help >/dev/null
./a --appimage-extract >/dev/null
for folder in "$PWD"/squashfs-root/usr/lib/fallback/*; do LD_LIBRARY_PATH="$folder:$LD_LIBRARY_PATH"; done
export LD_LIBRARY_PATH RIGGY_SOCKET=/nonexistent
view="$(squashfs-root/usr/bin/riggy-view --headless --quit-after 100 2>&1)" || { echo "$view"; exit 1; }
case "$view" in *ERROR*) echo "$view"; exit 1 ;; esac
for room in "$PWD"/squashfs-root/usr/bin/rooms/*.pck; do
  [ -e "$room" ] || continue
  view="$(RIGGY_ROOM="$room" squashfs-root/usr/bin/riggy-view --headless --quit-after 100 2>&1)" || { echo "$view"; exit 1; }
  case "$view" in *ERROR*) echo "$view"; exit 1 ;; esac
done
squashfs-root/usr/bin/wireproxy --version >/dev/null
server="$(squashfs-root/usr/bin/tts-server --help 2>&1 || true)"
case "$server" in *--model*) ;; *) echo "$server"; exit 1 ;; esac
'
for image in ubuntu:22.04 debian:12 fedora:42; do
  { docker run --rm -i "$image" sh -c "$inside" <"$file" && echo "AppImage: starts in $image"; } &
  runs+=($!)
done
for run in "${runs[@]}"; do wait "$run" || { echo "AppImage: FAILED in a container" >&2; exit 1; }; done
