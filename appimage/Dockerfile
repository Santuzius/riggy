# Build environment for the AppImage (scripts/build-appimage.sh). Ubuntu 22.04 has glibc 2.35, so the programs run on that and every newer distribution.
FROM ubuntu:22.04
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends build-essential cmake ninja-build pkg-config libclang-dev clang curl ca-certificates git file gnupg patchelf desktop-file-utils libxkbcommon-x11-0 libxcursor1 libxinerama1 libxrandr2 libxi6 libxrender1 libxext6 >/dev/null
# glslc is not in Ubuntu 22.04; the speech server's own Dockerfile takes it from LunarG as well.
RUN curl -sSfL https://packages.lunarg.com/lunarg-signing-key-pub.asc | gpg --dearmor -o /usr/share/keyrings/lunarg.gpg \
 && echo "deb [signed-by=/usr/share/keyrings/lunarg.gpg] https://packages.lunarg.com/vulkan/1.3.296 jammy main" > /etc/apt/sources.list.d/lunarg.list \
 && apt-get update -qq && apt-get install -y -qq --no-install-recommends shaderc vulkan-headers spirv-headers libvulkan-dev >/dev/null && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup PATH=/opt/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | CARGO_HOME=/opt/cargo sh -s -- -y --profile minimal --default-toolchain stable --no-modify-path >/dev/null 2>&1 && chmod -R a+rX /opt/rustup /opt/cargo
# The magic bytes are blanked so that a host which starts AppImages through binfmt_misc (NixOS) starts it directly.
RUN curl -sSfLo /opt/appimagetool https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage && chmod a+x /opt/appimagetool && printf '\0\0\0' | dd of=/opt/appimagetool bs=1 seek=8 conv=notrunc status=none
# ALSA for the core's sound; libgomp for the speech server.
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends libasound2-dev libgomp1 >/dev/null && rm -rf /var/lib/apt/lists/*
COPY --chmod=0755 build-inside.sh /opt/build-inside.sh
