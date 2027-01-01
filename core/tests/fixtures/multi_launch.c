// SPDX-License-Identifier: GPL-3.0-only
#include <windows.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
    char marker[256] = {0}, cwd[4096] = {0};
    GetEnvironmentVariableA("CELLAR_SMOKE_MARK", marker, sizeof(marker));
    GetCurrentDirectoryA(sizeof(cwd), cwd);
    printf("CELLAR_MULTI_PID=%lu MARK=%s CWD=%s\n", (unsigned long)GetCurrentProcessId(), marker, cwd);
    fflush(stdout);
    if (argc > 1 && strcmp(argv[1], "hold") == 0) Sleep(600000);
    return 0;
}
