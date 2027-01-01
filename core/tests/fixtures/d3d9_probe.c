/* SPDX-License-Identifier: GPL-3.0-only
 * A small real Windows process: loads D3D9 dynamically and exercises
 * Direct3DCreate9/device enumeration. No protected game assets or rendering.
 */
#define COBJMACROS
#include <windows.h>
#include <d3d9.h>
#include <stdio.h>
typedef IDirect3D9 *(WINAPI *Create9)(UINT);
int main(void) {
    HMODULE lib=LoadLibraryW(L"d3d9.dll");
    if(!lib){printf("CELLAR_D3D9_LOAD_FAILED %lu\n",GetLastError());return 8;}
    FARPROC func=GetProcAddress(lib,"Direct3DCreate9");
    if(!func){puts("CELLAR_D3D9_SYMBOL_FAILED");return 9;}
    puts("CELLAR_D3D9_LOADED");fflush(stdout);
    Create9 create=(Create9)func;
    IDirect3D9 *d3d=create(D3D_SDK_VERSION);
    if(d3d){
        printf("CELLAR_D3D9_ADAPTERS=%u\n",IDirect3D9_GetAdapterCount(d3d));
        IDirect3D9_Release(d3d);
    }else puts("CELLAR_D3D9_CREATE_UNAVAILABLE");
    fflush(stdout);
    FreeLibrary(lib);
    return 7;
}
