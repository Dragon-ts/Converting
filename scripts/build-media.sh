#!/usr/bin/env bash
# Run from repo root or the unpacked media source kit, on Linux or macOS.
set -euo pipefail
platform=$1
root=$PWD
src=$root/target/media-src
out=$root/target/media/$platform
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
prefix=$work/prefix
mkdir -p "$src" "$out/licenses" "$prefix"
while read -r hash url; do
  file=$src/${url##*/}
  if [[ ! -f $file ]]; then
    curl -fsSL --retry 4 --retry-all-errors --max-time 300 "$url" -o "$file"
  fi
  echo "$hash  $file" | shasum -a 256 -c -
  tar xf "$file" -C "$work"
done < scripts/media-sources.txt
cp scripts/{build-media.sh,media-sources.txt} "$out/"
cd "$work"
export PKG_CONFIG_LIBDIR=$prefix/lib/pkgconfig CPPFLAGS="-I$prefix/include" LDFLAGS="-L$prefix/lib"
export CFLAGS='-O2 -fPIC -Wno-error=implicit-function-declaration -Wno-error=incompatible-pointer-types'
export CXXFLAGS='-O2 -fPIC'
host=(); cross=(); exe=ffmpeg
case "$platform" in
  windows-x86_64)
    host=(--host=x86_64-w64-mingw32)
    cross=(--enable-cross-compile --cross-prefix=x86_64-w64-mingw32- --target-os=mingw32 --arch=x86_64 --extra-ldflags=-static)
    exe=ffmpeg.exe ;;
  macos-*) export MACOSX_DEPLOYMENT_TARGET=12.0 CC=clang CXX=clang++ ;;
  linux-x86_64) ;;
  *) exit 2 ;;
esac
build() {
  local dir=$1; shift
  (cd "$dir"; ./configure --prefix="$prefix" --disable-shared --enable-static ${host[@]+"${host[@]}"} "$@"; make -j4; make install)
}
build lame-3.100 --disable-frontend --disable-decoder --disable-gtktest --disable-asm
build libogg-1.3.5
# Modern Apple ld rejects the obsolete architecture switch in Vorbis configure.
if [[ $platform == macos-* ]]; then
  sed -i.bak 's/-force_cpusubtype_ALL//g' libvorbis-1.3.7/configure
fi
build libvorbis-1.3.7 --disable-oggtest
build opus-1.5.2 --disable-doc --disable-extra-programs --disable-asm --disable-rtcd --disable-intrinsics
build opencore-amr-0.1.6 --disable-amrwb
for dir in lame-* libogg-* libvorbis-* opus-* opencore-* ffmpeg-*; do
  mkdir -p "$out/licenses/$dir"
  cp "$dir"/{COPYING*,LICENSE*} "$out/licenses/$dir/" 2>/dev/null || test -n "$(ls "$out/licenses/$dir")"
done
cd ffmpeg-8.1.4
./configure ${cross[@]+"${cross[@]}"} --disable-autodetect --disable-network --disable-doc --disable-debug --disable-x86asm --disable-ffplay --disable-ffprobe --disable-everything --enable-ffmpeg --enable-version3 --enable-static --disable-shared --pkg-config=pkg-config --pkg-config-flags=--static --extra-cflags="-I$prefix/include" --extra-ldflags="-L$prefix/lib" --enable-libmp3lame --enable-libvorbis --enable-libopus --enable-libopencore-amrnb --enable-protocol=file --enable-demuxer=aac,ac3,eac3,aiff,amr,ape,asf,au,avi,caf,dts,flac,flv,matroska,mov,mp3,mpegps,mpegts,ogg,oma,tta,w64,wav,wv,mpc,mpc8,dsf,dsdiff,tak,rm,loas,sox,spdif,mlp,truehd --enable-parser=amr,aac,aac_latm,ac3,dca,flac,mpegaudio,opus,vorbis,mlp,tak --enable-decoder='pcm_*,adpcm_*,aac*,ac3*,eac3,alac,amr*,ape,atrac*,cook,dca,dsd*,flac,mp1*,mp2*,mp3*,mlp,mpc*,opus,ra_*,speex,tak,truehd,tta,vorbis,wavpack,wma*' --enable-encoder=libmp3lame,flac,pcm_s16le,pcm_s16be,aac,libopus,libvorbis,alac,wmav2,wavpack,ac3,eac3,libopencore_amrnb --enable-muxer=mp3,flac,wav,ipod,opus,ogg,adts,aiff,asf,wv,ac3,eac3,caf,au,amr --enable-filter=aresample,aformat,anull,atrim,sine --enable-indev=lavfi --enable-bsf=aac_adtstoasc
make -j4 "$exe"
cp "$exe" "$out/"
