// SPDX-License-Identifier: GPL-3.0-only
// No CRT or extra Windows dependencies: only kernel32 imports.
typedef unsigned long DWORD;
typedef int BOOL;
typedef void *HANDLE;
#if defined(_M_IX86)
#define WAPI __stdcall
#else
#define WAPI
#endif
__declspec(dllimport) HANDLE WAPI GetStdHandle(DWORD);
__declspec(dllimport) BOOL WAPI WriteFile(HANDLE,const void*,DWORD,DWORD*,void*);
__declspec(dllimport) __declspec(noreturn) void WAPI ExitProcess(DWORD);
void entry(void) {
#ifdef _M_X64
    static const char msg[]="CELLAR_WINE_PE64=PASS\r\n";
#else
    static const char msg[]="CELLAR_WINE_PE32=PASS\r\n";
#endif
    DWORD written=0;
    BOOL ok=WriteFile(GetStdHandle((DWORD)-11),msg,sizeof(msg)-1,&written,0);
    ExitProcess(ok && written==sizeof(msg)-1 ? 0 : 1);
}
