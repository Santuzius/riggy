#!/usr/bin/env bash
# Packs SearXNG, the program behind the search, with a Python of its own into temp/search/: searxng-<version>-x86_64.tar.zst, which runs on distributions with glibc 2.28 or newer. The version is the day of SearXNG's newest change. Riggy fetches the pack and updates it apart from itself (doc/release.md). scripts/sign-search.sh signs it, apart from this script, which runs foreign code.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$PWD/temp/search"
work="$out/work"
python_series=3.14
rm -rf "$out"
mkdir -p "$work"

echo "== Python"
builds=https://github.com/astral-sh/python-build-standalone/releases
tag="$(basename "$(curl -sSfL -o /dev/null -w '%{url_effective}' "$builds/latest")")"
curl -sSfL "$builds/download/$tag/SHA256SUMS" -o "$work/sums"
name="$(awk '{print $2}' "$work/sums" | grep -E "^cpython-$python_series\.[0-9]+\+$tag-x86_64-unknown-linux-gnu-install_only_stripped\.tar\.gz$")"
curl -sSfL "$builds/download/$tag/$name" -o "$work/$name"
(cd "$work" && grep -F " $name" sums | sha256sum --check --quiet)
mkdir "$work/pack"
tar -C "$work/pack" -xzf "$work/$name"
python="$work/pack/python/bin/python$python_series"

echo "== SearXNG"
git clone --quiet --depth 1 https://github.com/searxng/searxng "$work/searxng"
revision="$(git -C "$work/searxng" rev-parse HEAD)"
version="$(TZ=UTC git -C "$work/searxng" log -1 --format=%cd --date=format-local:%Y.%m.%d)"
packages="$work/pack/python/lib/python$python_series/site-packages"
"$python" -I -m pip install --quiet --disable-pip-version-check --no-cache-dir --only-binary :all: -r "$work/searxng/requirements.txt"
# Its own version would otherwise be asked from git while it runs.
(cd "$work/searxng" && "$python" -m searx.version freeze >/dev/null)
cp -r "$work/searxng/searx" "$packages/"
cp "$work/searxng/LICENSE" "$work/pack/LICENSE"

echo "== Leave out what a server does not need"
"$python" -I -m pip uninstall --quiet --yes pip
library="$work/pack/python/lib/python$python_series"
rm -rf "$work/pack/python"/{include,share} "$work/pack/python/lib"/{pkgconfig,libpython*,tcl*,tk*,itcl*,thread*,libtcl*,libtk*} "$library"/{idlelib,tkinter,turtledemo,ensurepip,test,config-*,lib-dynload/_tkinter*}
find "$work/pack/python/bin" -mindepth 1 ! -name "python$python_series" -delete
find "$packages" -type d \( -name tests -o -name test \) -prune -exec rm -rf {} +
find "$work/pack" -name __pycache__ -prune -exec rm -rf {} +
"$python" -I -m compileall -q -j 0 --invalidation-mode unchecked-hash "$library"

cat >"$work/pack/searxng-run" <<END
#!/bin/sh
here="\$(dirname "\$(readlink -f "\$0")")"
exec "\$here/python/bin/python$python_series" -I -c "from searx.webapp import run; run()"
END
chmod +x "$work/pack/searxng-run"
cat >"$work/pack/README" <<END
SearXNG $version (https://github.com/searxng/searxng/tree/$revision), packed for Riggy (https://github.com/Santuzius/riggy).
SearXNG is under the AGPL 3 or later (LICENSE), its source is in python/lib/python$python_series/site-packages/searx. The licenses of the libraries are in the .dist-info folders next to it. Python comes from https://github.com/astral-sh/python-build-standalone ($tag).
END

echo "== Pack"
pack="searxng-$version-x86_64.tar.zst"
tar -C "$work/pack" --sort=name --owner=0 --group=0 --numeric-owner -cf - . | zstd -q -19 -T0 -o "$out/$pack"
echo "$revision" >"$out/revision"
rm -rf "$work"
ls -l "$out"
