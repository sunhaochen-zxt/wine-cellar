// SPDX-License-Identifier: GPL-3.0-only
// Minimal external Win32 graphical program. No CRT or redistributables.
typedef unsigned short WCHAR;
typedef unsigned long DWORD;
typedef void* HWND;
#if defined(_M_IX86)
#define WAPI __stdcall
#define TITLE L"Wine Cellar - x86 GUI"
#define BODY L"External 32-bit Windows program.\nClick OK to complete the GUI test."
#else
#define WAPI
#define TITLE L"Wine Cellar - x64 GUI"
#define BODY L"External 64-bit Windows program.\nClick OK to complete the GUI test."
#endif
__declspec(dllimport) int WAPI MessageBoxW(HWND,const WCHAR*,const WCHAR*,unsigned int);
__declspec(dllimport) __declspec(noreturn) void WAPI ExitProcess(DWORD);

void entry(void){
    int r=MessageBoxW(0,BODY,TITLE,0x40u);
    ExitProcess(r==1?0u:1u);
}
