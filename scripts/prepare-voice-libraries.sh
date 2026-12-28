#!/bin/sh
# Leave in a new folder what the package gives for the voices of the user: the libraries of RHVoice, built
# from its pinned sources, ONNX Runtime and the Spanish of RHVoice, with their licences.
#
# Usage: scripts/prepare-voice-libraries.sh NEW_FOLDER [FOLDER_OF_ONNX_RUNTIME]
#
# The folder of ONNX Runtime has libonnxruntime.so.1.31.1, LICENSE and ThirdPartyNotices.txt; by default
# ~/ort-1.31.1, which scripts/extract-onnx-runtime.py makes. It needs git, a C++ compiler, pkg-config and
# scons, and takes about five minutes.
set -eu
. "$(dirname -- "$0")/lib/voice_files.sh"
version=1.18.5
revision=6929324d2f0486dc889aebe4e0a630d9ea30b143
runtime=libonnxruntime.so.1.31.1

[ "$#" -ge 1 ] || { sed -n '2,10p' "$0"; exit 2; }
# the sources are built from their own folder, where a relative path would be another one
case "$1" in
  /*) destination=$1 ;;
  *) destination=$PWD/$1 ;;
esac
onnx=${2:-$HOME/ort-1.31.1}
[ ! -e "$destination" ] || { echo "error: $destination is already there" >&2; exit 2; }
for needed in "$onnx/$runtime" "$onnx/LICENSE" "$onnx/ThirdPartyNotices.txt"; do
  [ -f "$needed" ] || { echo "error: $needed is missing" >&2; exit 2; }
done
for program in git c++ pkg-config scons strip; do
  command -v "$program" >/dev/null 2>&1 || { echo "error: $program is missing" >&2; exit 2; }
done

work=$(mktemp -d "$destination.XXXXXX")
trap 'rm -rf -- "${work:?}"' EXIT
trap 'exit 143' HUP INT TERM
source_tree=$work/source
timeout 180 git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$version" \
  https://github.com/RHVoice/RHVoice.git "$source_tree"
[ "$(git -C "$source_tree" rev-parse HEAD)" = "$revision" ] || { echo "error: another RHVoice" >&2; exit 1; }
# The submodules come at the revision that the sources name.
timeout 300 git -C "$source_tree" submodule --quiet update --init --depth 1 -- \
  external/libs/boost data/languages/Spanish
(cd "$source_tree" && timeout 1800 nice -n 10 scons -j4 --quiet prefix="$work/built" languages=spanish \
  audio_libs=none install)

ready=$work/ready
mkdir -p "$ready/licenses"
for library in libRHVoice.so.5 libRHVoice_core.so.10; do
  install -m 644 "$work/built/lib/$library" "$ready/$library"
done
strip --strip-unneeded "$ready"/libRHVoice*.so.*
install -m 644 "$onnx/$runtime" "$ready/libonnxruntime.so"
cp -R "$work/built/share/RHVoice/languages/Spanish" "$ready/RHVoice-language-Spanish"
install -m 644 "$onnx/LICENSE" "$ready/licenses/ONNX-Runtime-LICENSE.txt"
install -m 644 "$onnx/ThirdPartyNotices.txt" "$ready/licenses/ONNX-Runtime-ThirdPartyNotices.txt"
install -m 644 "$source_tree/LICENSE.md" "$ready/licenses/RHVoice-LICENSE.md"
install -m 644 "$source_tree/licenses/gpl-2.0.txt" "$source_tree/licenses/gpl-3.0.txt" "$ready/licenses/"
cat >"$ready/licenses/SOURCES.txt" <<SOURCES
RHVoice $version, without changes: https://github.com/RHVoice/RHVoice, revision $revision.
Spanish of RHVoice, without changes: the submodule data/languages/Spanish of that revision.
ONNX Runtime 1.31.1, without changes: https://github.com/microsoft/onnxruntime
SOURCES
list_voice_files "$ready"
mv -T -- "$ready" "$destination"
echo "ready: $destination"
