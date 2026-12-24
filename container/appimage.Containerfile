# Build environment for OtakuBox's AppImage (`npm run release`, scripts/appimage.mjs).
#
# An AppImage runs on any distribution whose glibc is at least as new as the one it was built
# against. Ubuntu 22.04 has glibc 2.35, so the AppImage runs on distributions from about 2022 on.
#
# The GStreamer packages here are what the player inside the AppImage runs on: scripts/appimage.mjs
# picks the plugins it needs from them, and scripts/notices.mjs checks the licence of every
# library that ends up in the AppImage.
#
# Only the toolchain lives in the image. The source, caches and outputs are mounted from the
# project folder at run time, so rebuilding the image never touches them.
FROM docker.io/library/ubuntu:22.04

ARG RUST_VERSION=1.100.0
ARG NODE_VERSION=22.23.1

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl file pkg-config xz-utils patchelf \
      libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libssl-dev \
      libdbus-1-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-tools \
      gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
      gstreamer1.0-plugins-ugly gstreamer1.0-libav gstreamer1.0-pulseaudio \
 && rm -rf /var/lib/apt/lists/*

# FFmpeg for GStreamer's libav plugin, with sound decoders only. Ubuntu's own build can't be
# shipped with OtakuBox: it needs libzvbi (teletext), parts of which are GPL version 2 *only*,
# and that can't be combined with GPL-3.0-or-later. This is Ubuntu's source (checked by apt's
# signatures, with its security patches), built without any GPL or outside parts: LGPL-2.1+.
RUN sed -n 's/^deb /deb-src /p' /etc/apt/sources.list > /etc/apt/sources.list.d/src.list \
 && apt-get update \
 && mkdir /tmp/ffmpeg && cd /tmp/ffmpeg && apt-get source ffmpeg \
 && mkdir -p /opt/ffmpeg/share && dpkg-parsechangelog -l ffmpeg-*/debian/changelog -S Version > /opt/ffmpeg/share/version \
 && cp ffmpeg-*/debian/copyright ffmpeg-*/COPYING.LGPLv2.1 /opt/ffmpeg/share/ \
 && cd ffmpeg-*/ \
 && ./configure --prefix=/opt/ffmpeg --enable-shared --disable-static --disable-programs --disable-doc \
      --disable-autodetect --disable-x86asm --disable-network --disable-everything \
      --enable-decoder=wmav1,wmav2,wmapro,wmalossless,wmavoice,aac,aac_latm,mp1float,mp2float,mp3float,ac3,eac3,dca,alac,truehd,mlp,ape,tta,tak,wavpack,cook,sipr,ra_144,ra_288,atrac3,atrac3p,amrnb,amrwb,adpcm_ms,adpcm_ima_wav,adpcm_ima_qt,adpcm_swf,adpcm_yamaha,gsm_ms,nellymoser,qdm2,mace3,mace6,pcm_bluray,pcm_dvd,pcm_alaw,pcm_mulaw,truespeech,imc,metasound,twinvq \
      > /opt/ffmpeg/share/configure.txt \
 && make -j"$(nproc)" > /dev/null && make install > /dev/null \
 && grep '^License' /opt/ffmpeg/share/configure.txt && grep -q '^License: LGPL version 2.1 or later' /opt/ffmpeg/share/configure.txt \
 && cd / && rm -rf /tmp/ffmpeg /var/lib/apt/lists/*

# Rust, readable by any user (the build runs as the host user through --userns=keep-id).
ENV RUSTUP_HOME=/opt/rustup PATH=/opt/cargo/bin:/opt/node/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/rustup-init.sh \
 && CARGO_HOME=/opt/cargo sh /tmp/rustup-init.sh -y --no-modify-path --profile minimal \
      --default-toolchain "$RUST_VERSION" \
 && rm /tmp/rustup-init.sh \
 && chmod -R a+rX /opt/rustup /opt/cargo

# Node from nodejs.org (22.04's own is too old for Vite), checked against the published sums.
RUN cd /tmp \
 && curl -fsSLO "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-linux-x64.tar.xz" \
 && curl -fsSLO "https://nodejs.org/dist/v$NODE_VERSION/SHASUMS256.txt" \
 && grep " node-v$NODE_VERSION-linux-x64.tar.xz\$" SHASUMS256.txt | sha256sum -c - \
 && mkdir /opt/node \
 && tar -xJf "node-v$NODE_VERSION-linux-x64.tar.xz" -C /opt/node --strip-components=1 \
 && rm "node-v$NODE_VERSION-linux-x64.tar.xz" SHASUMS256.txt

# To look into the finished AppImage (scripts/release.mjs).
RUN apt-get update && apt-get install -y --no-install-recommends squashfs-tools && rm -rf /var/lib/apt/lists/*

WORKDIR /build/otakubox
