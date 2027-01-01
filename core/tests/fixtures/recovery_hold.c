// SPDX-License-Identifier: GPL-3.0-only
// Disposable Wine process remains alive until an external test marker is
// written. It exits naturally, never requiring an automatic recovery kill.
#include <windows.h>
#include <stdio.h>
int main(void) {
    printf("RECOVERY_HOLDER_READY\n");
    fflush(stdout);
    for (unsigned i=0; i<6000; ++i) {
        if (GetFileAttributesW(L"C:\\cellar-release-hold") != INVALID_FILE_ATTRIBUTES) {
            HANDLE file=CreateFileW(L"C:\\cellar-holder-done",GENERIC_WRITE,0,NULL,CREATE_ALWAYS,FILE_ATTRIBUTE_NORMAL,NULL);
            if(file==INVALID_HANDLE_VALUE)return 2;
            const char text[]="EXITED_NATURALLY";DWORD written=0;
            BOOL ok=WriteFile(file,text,sizeof(text)-1,&written,NULL);
            CloseHandle(file);
            return ok && written==sizeof(text)-1 ? 0 : 3;
        }
        Sleep(100);
    }
    return 4;
}
