/* SPDX-License-Identifier: GPL-3.0-only */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static LRESULT CALLBACK window_proc(HWND window, UINT msg, WPARAM w, LPARAM l) {
    return DefWindowProcW(window,msg,w,l);
}
int main(int argc, char **argv) {
    HINSTANCE instance=GetModuleHandleW(NULL);
    WNDCLASSW cls={0}; cls.lpfnWndProc=window_proc; cls.hInstance=instance; cls.lpszClassName=L"CellarSmokeTest";
    if (!RegisterClassW(&cls)) { fprintf(stderr,"register_failed=%lu\n",GetLastError()); return 8; }
    HWND window=CreateWindowExW(0,cls.lpszClassName,L"Wine Cellar EXE smoke",WS_OVERLAPPEDWINDOW,
       CW_USEDEFAULT,CW_USEDEFAULT,360,180,NULL,NULL,instance,NULL);
    if (!window) { fprintf(stderr,"window_failed=%lu\n",GetLastError()); return 9; }
    ShowWindow(window,SW_SHOW); UpdateWindow(window);
    printf("CELLAR_WINE_WINDOW_OK argv=%s\n",argc>1?argv[1]:"none"); fflush(stdout);
    DWORD until=GetTickCount() + (argc>1 && strcmp(argv[1],"hold")==0 ? 120000 : 1500);
    while ((LONG)(until-GetTickCount())>0) {
        MSG msg; while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) { TranslateMessage(&msg); DispatchMessageW(&msg); }
        Sleep(20);
    }
    DestroyWindow(window);
    printf("CELLAR_WINE_EXIT_OK\n"); fflush(stdout);
    return 7;
}
