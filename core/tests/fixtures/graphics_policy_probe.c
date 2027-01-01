// SPDX-License-Identifier: GPL-3.0-only
// Probe real module selection without rendering/game assets.
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
int main(int argc,char **argv) {
    const char *names[]={"d3d9.dll","d3d11.dll","dxgi.dll","d3d12.dll","nvapi64.dll"};
    HMODULE mods[5]={0};
    for(int i=0;i<5;i++){
        mods[i]=LoadLibraryA(names[i]);
        printf("POLICY_MODULE %s %d\n",names[i],mods[i]!=NULL);
    }
    const char *config=getenv("DXVK_CONFIG");
    printf("POLICY_DXVK_CONFIG=%s\n",config?config:"");
    fflush(stdout);
    puts("CELLAR_POLICY_READY");fflush(stdout);
    if(argc==2&&strcmp(argv[1],"hold")==0){
        DWORD start=GetTickCount();
        while(GetFileAttributesW(L"C:\\cellar-graphics-release")==INVALID_FILE_ATTRIBUTES){
            if(GetTickCount()-start>120000){puts("POLICY_HOLD_TIMEOUT");return 3;}
            Sleep(100);
        }
    }
    for(int i=4;i>=0;i--)if(mods[i])FreeLibrary(mods[i]);
    puts("CELLAR_POLICY_EXIT");
    return 0;
}
