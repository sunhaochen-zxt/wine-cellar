// SPDX-License-Identifier: GPL-3.0-only
// Loading a DLL and finding its API entry point is not the same as hardware
// feature support. Do not initialize a fake NVIDIA device in this fixture.
#include <windows.h>
#include <stdio.h>
int main(void) {
    HMODULE nvapi = LoadLibraryW(L"nvapi64.dll");
    if (!nvapi) {
        printf("NVAPI_NATIVE_LOAD_FAILED error=%lu\n", (unsigned long)GetLastError());
        return 2;
    }
    if (!GetProcAddress(nvapi, "nvapi_QueryInterface")) {
        printf("NVAPI_QUERY_ENTRY_MISSING\n");
        FreeLibrary(nvapi);
        return 3;
    }
    printf("NVAPI_NATIVE_DLL_AND_QUERY_ENTRY_OK\n");
    HMODULE optical_flow = LoadLibraryW(L"nvofapi64.dll");
    if (optical_flow) {
        printf("NVOFAPI_DLL_LOAD_OK\n");
        FreeLibrary(optical_flow);
    } else {
        printf("NVOFAPI_DLL_LOAD_UNAVAILABLE error=%lu\n", (unsigned long)GetLastError());
    }
    FreeLibrary(nvapi);
    return 0;
}
