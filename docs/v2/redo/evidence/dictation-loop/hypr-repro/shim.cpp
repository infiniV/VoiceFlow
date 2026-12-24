// Gives Aquamarine's headless backend a render node, so Hyprland starts with no DRM card and no parent compositor.
#include <fcntl.h>
#include <stdlib.h>
extern "C" int vf_fd() { static int fd = open(getenv("VF_RENDER"), O_RDWR | O_CLOEXEC); return fd; }
extern "C" int _ZN10Aquamarine16CHeadlessBackend5drmFDEv(void*) { return vf_fd(); }
extern "C" int _ZN10Aquamarine16CHeadlessBackend15drmRenderNodeFDEv(void*) { return vf_fd(); }
