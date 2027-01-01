// SPDX-License-Identifier: GPL-3.0-only
// Real PE32+ probe: report native DLL loading and the device-create result.
// A missing/unsupported Vulkan feature is reported honestly, not a false pass.
#define COBJMACROS
#include <windows.h>
#include <d3d12.h>
#include <stdio.h>
typedef HRESULT (WINAPI *create_device_fn)(IUnknown *, D3D_FEATURE_LEVEL, REFIID, void **);
int main(void) {
    HMODULE dll = LoadLibraryW(L"d3d12.dll");
    HMODULE core = LoadLibraryW(L"d3d12core.dll");
    if (!dll || !core) {
        printf("D3D12_LOAD_FAILED %lu\n", (unsigned long)GetLastError());
        return 2;
    }
    create_device_fn create = (create_device_fn)(void *)GetProcAddress(dll,"D3D12CreateDevice");
    if (!create) return 3;
    const GUID iid = {0x189819f1,0x1db6,0x4b57,{0xbe,0x54,0x18,0x21,0x33,0x9b,0x85,0xf7}};
    ID3D12Device *device = NULL;
    HRESULT hr = create(NULL,D3D_FEATURE_LEVEL_11_0,&iid,(void **)&device);
    printf("D3D12_NATIVE_MODULES_LOADED\nD3D12_CREATE_HRESULT=0x%08lx\n",(unsigned long)(unsigned int)hr);
    if (SUCCEEDED(hr) && device) {
        printf("D3D12_DEVICE_OK\n");
        ID3D12Device_Release(device);
    } else {
        printf("D3D12_DEVICE_UNAVAILABLE\n");
    }
    FreeLibrary(core);FreeLibrary(dll);
    return 7;
}
