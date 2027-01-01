// SPDX-License-Identifier: GPL-3.0-only
// Device diagnostic only: no Wine payload, no root, no privileged operation.
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/utsname.h>
#include <unistd.h>

int main(int argc, char **argv) {
    struct utsname info;
    if (uname(&info) == 0) printf("kernel_arch=%s\n", info.machine);
    printf("page_size=%ld\n", sysconf(_SC_PAGESIZE));
    const char *value = getenv("CELLAR_PROBE_VALUE");
    int args_ok = argc == 4 && strcmp(argv[1], "with spaces") == 0 &&
        strcmp(argv[2], "测试 🍷") == 0 && strcmp(argv[3], "") == 0;
    int env_ok = value && strcmp(value, "native probe") == 0;
    printf("literal_args=%s\n", args_ok ? "PASS" : "FAIL");
    printf("literal_env=%s\n", env_ok ? "PASS" : "FAIL");

    int fd = open("/dev/ntsync", O_RDWR | O_CLOEXEC);
    if (fd >= 0) {
        printf("ntsync_open=PASS (no ioctl performed)\n");
        close(fd);
    } else {
        int saved = errno;
        printf("ntsync_open=UNAVAILABLE errno=%d (%s)\n", saved, strerror(saved));
    }
    // This only tests library visibility in the child. It does NOT create a
    // Vulkan device or establish hardware acceleration or Wine compatibility.
    void *vk = dlopen("libvulkan.so", RTLD_NOW | RTLD_LOCAL);
    if (vk) {
        printf("vulkan_loader=VISIBLE\n");
        typedef int32_t (*EnumerateVersion)(uint32_t *);
        EnumerateVersion enumerate = (EnumerateVersion)dlsym(vk, "vkEnumerateInstanceVersion");
        uint32_t version = 0;
        if (enumerate && enumerate(&version) == 0)
            printf("vulkan_loader_api=%u.%u.%u\n", (version >> 22) & 0x7f,
                (version >> 12) & 0x3ff, version & 0xfff);
        dlclose(vk);
    } else {
        printf("vulkan_loader=UNAVAILABLE\n");
    }
    printf("CELLAR_NATIVE_CHILD=%s\n", args_ok && env_ok ? "PASS" : "FAIL");
    return args_ok && env_ok ? 0 : 1;
}
