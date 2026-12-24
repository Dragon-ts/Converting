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
x264_args=(); vpx_target=; vpx_cross=
case "$platform" in
  windows-x86_64)
    host=(--host=x86_64-w64-mingw32)
    cross=(--enable-cross-compile --cross-prefix=x86_64-w64-mingw32- --target-os=mingw32 --arch=x86_64 --extra-ldflags=-static)
    x264_args=(--host=x86_64-w64-mingw32 --cross-prefix=x86_64-w64-mingw32-)
    vpx_target=x86_64-win64-gcc
    vpx_cross=x86_64-w64-mingw32-
    exe=ffmpeg.exe ;;
  macos-arm64) export MACOSX_DEPLOYMENT_TARGET=12.0 CC=clang CXX=clang++; vpx_target=arm64-darwin23-gcc ;;
  macos-*) export MACOSX_DEPLOYMENT_TARGET=12.0 CC=clang CXX=clang++; vpx_target=x86_64-darwin23-gcc ;;
  linux-x86_64) vpx_target=x86_64-linux-gcc ;;
  *) exit 2 ;;
esac
build() {
  local dir=$1; shift
  (cd "$dir"; ./configure --prefix="$prefix" --disable-shared --enable-static ${host[@]+"${host[@]}"} "$@"; make -j4; make install)
}
build_x264() {
  (cd x264-*; ./configure --prefix="$prefix" --enable-static --disable-cli --disable-opencl --disable-asm ${x264_args[@]+"${x264_args[@]}"}; make -j4; make install)
}
build_vpx() {
  (
    cd libvpx-1.15.2
    local config=(--prefix="$prefix" --target="$vpx_target" --disable-shared --enable-static
      --disable-examples --disable-tools --disable-docs --disable-unit-tests)
    if [[ -n $vpx_cross ]]; then
      CROSS=$vpx_cross ./configure "${config[@]}"
    else
      ./configure "${config[@]}"
    fi
    make -j4; make install
  )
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
build_x264
build_vpx
for dir in lame-* libogg-* libvorbis-* opus-* opencore-* x264-* libvpx-* ffmpeg-*; do
  mkdir -p "$out/licenses/$dir"
  cp "$dir"/{COPYING*,LICENSE*,PATENTS*} "$out/licenses/$dir/" 2>/dev/null || test -n "$(ls "$out/licenses/$dir")"
done
cd ffmpeg-8.1.4
./configure ${cross[@]+"${cross[@]}"} --disable-autodetect --disable-network --disable-doc --disable-debug --disable-x86asm --disable-ffplay --disable-ffprobe --disable-everything --enable-ffmpeg --enable-gpl --enable-version3 --enable-static --disable-shared --pkg-config=pkg-config --pkg-config-flags=--static --extra-cflags="-I$prefix/include" --extra-ldflags="-L$prefix/lib" --enable-libmp3lame --enable-libvorbis --enable-libopus --enable-libopencore-amrnb --enable-libx264 --enable-libvpx --enable-protocol=file --enable-demuxer=aac,ac3,eac3,aiff,amr,ape,asf,au,avi,caf,dts,flac,flv,matroska,mov,mp3,mpegps,mpegts,mpegvideo,ogg,oma,tta,w64,wav,wv,mpc,mpc8,dsf,dsdiff,tak,rm,loas,sox,spdif,mlp,truehd --enable-parser=amr,aac,aac_latm,ac3,dca,flac,mpegaudio,opus,vorbis,mlp,tak,h264,hevc,vp8,vp9,av1,mpeg4video,mpegvideo --enable-decoder='pcm_*,adpcm_*,aac*,ac3*,eac3,alac,amr*,ape,atrac*,cook,dca,dsd*,flac,mp1*,mp2*,mp3*,mlp,mpc*,opus,ra_*,speex,tak,truehd,tta,vorbis,wavpack,wma*,h264,hevc,vp8,vp9,av1,mpeg4,mpeg1video,mpeg2video,mpegvideo,h263,flv,vc1,wmv3,msmpeg4,msmpeg4v1,msmpeg4v2,theora,mjpeg,prores,dnxhd,rawvideo,wrapped_avframe' --enable-encoder=libmp3lame,flac,pcm_s16le,pcm_s16be,aac,libopus,libvorbis,alac,wmav2,wavpack,ac3,eac3,libopencore_amrnb,libx264,libvpx_vp9,mpeg4,mpeg2video,mp2,wrapped_avframe --enable-muxer=mp3,flac,wav,ipod,opus,ogg,adts,aiff,asf,wv,ac3,eac3,caf,au,amr,mp4,mov,matroska,webm,avi,flv,mpeg1system,mpegts --enable-filter=aresample,aformat,anull,atrim,sine,scale,format,testsrc2 --enable-indev=lavfi --enable-bsf=aac_adtstoasc,h264_mp4toannexb,hevc_mp4toannexb,extract_extradata
missing=
for feature in CONFIG_LIBMP3LAME_ENCODER CONFIG_FLAC_ENCODER CONFIG_PCM_S16LE_ENCODER \
  CONFIG_PCM_S16BE_ENCODER CONFIG_AAC_ENCODER CONFIG_LIBOPUS_ENCODER \
  CONFIG_LIBVORBIS_ENCODER CONFIG_ALAC_ENCODER CONFIG_WMAV2_ENCODER \
  CONFIG_WAVPACK_ENCODER CONFIG_AC3_ENCODER CONFIG_EAC3_ENCODER \
  CONFIG_LIBOPENCORE_AMRNB_ENCODER CONFIG_LIBX264_ENCODER \
  CONFIG_LIBVPX_VP9_ENCODER CONFIG_MPEG4_ENCODER CONFIG_MPEG2VIDEO_ENCODER \
  CONFIG_MP2_ENCODER CONFIG_MP3_MUXER CONFIG_FLAC_MUXER CONFIG_WAV_MUXER \
  CONFIG_IPOD_MUXER CONFIG_OPUS_MUXER CONFIG_OGG_MUXER CONFIG_ADTS_MUXER \
  CONFIG_AIFF_MUXER CONFIG_ASF_MUXER CONFIG_WV_MUXER CONFIG_AC3_MUXER \
  CONFIG_EAC3_MUXER CONFIG_CAF_MUXER CONFIG_AU_MUXER CONFIG_AMR_MUXER \
  CONFIG_MP4_MUXER CONFIG_MOV_MUXER CONFIG_MATROSKA_MUXER CONFIG_WEBM_MUXER \
  CONFIG_AVI_MUXER CONFIG_FLV_MUXER CONFIG_MPEG1SYSTEM_MUXER CONFIG_MPEGTS_MUXER \
  CONFIG_MPEGVIDEO_DEMUXER; do
  grep -q "^$feature=yes$" ffbuild/config.mak || missing="$missing $feature"
done
if [[ -n $missing ]]; then echo "FFmpeg 配置缺少:$missing" >&2; exit 1; fi
make -j4 "$exe"
cp "$exe" "$out/"
