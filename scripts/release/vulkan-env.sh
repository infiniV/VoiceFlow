# shellcheck shell=bash
# Source this before compiling the `vulkan` feature in the Debian 12 container: it points at the SDK linux-deps.sh unpacked.
# Does nothing where that SDK is absent, so the system's own Vulkan tools are used.
export VULKAN_SDK=${VULKAN_SDK:-/opt/vulkan/1.4.309.0/x86_64}
if [ -d "$VULKAN_SDK" ]; then
  export PATH="$VULKAN_SDK/bin:$PATH" CMAKE_PREFIX_PATH="$VULKAN_SDK" CPLUS_INCLUDE_PATH="$VULKAN_SDK/include"
  export LD_LIBRARY_PATH="$VULKAN_SDK/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
else
  unset VULKAN_SDK
fi
