// SPDX-License-Identifier: GPL-3.0-only
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <stdio.h>
#include <wchar.h>
#include <string.h>

static int CALLBACK font_callback(
    const LOGFONTW *font, const TEXTMETRICW *metric, DWORD kind, LPARAM param) {
    (void)metric; (void)kind;
    if (wcscmp(font->lfFaceName, L"Cellar Fixture Font") == 0) {
        *(int *)param = 1;
        return 0;
    }
    return 1;
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    if (strcmp(argv[1], "win7") == 0 || strcmp(argv[1], "win10") == 0) {
        OSVERSIONINFOW version = { .dwOSVersionInfoSize = sizeof(version) };
        typedef LONG (WINAPI *RtlGetVersionFn)(OSVERSIONINFOW *);
        FARPROC raw = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlGetVersion");
        RtlGetVersionFn f;
        memcpy(&f, &raw, sizeof(f));
        if (!f || f(&version)) return 3;
        printf("WINDOWS_VERSION=%lu.%lu\n", version.dwMajorVersion, version.dwMinorVersion);
        return strcmp(argv[1], "win7") == 0
            ? !(version.dwMajorVersion == 6 && version.dwMinorVersion == 1)
            : !(version.dwMajorVersion == 10 && version.dwMinorVersion == 0);
    }
    if (strcmp(argv[1], "drive") == 0) {
        char buf[16] = {0}; DWORD count;
        HANDLE h = CreateFileW(L"D:\\cellar-drive-marker.txt", GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        if (h == INVALID_HANDLE_VALUE) return 4;
        BOOL ok = ReadFile(h, buf, sizeof(buf)-1, &count, NULL);
        CloseHandle(h);
        if (!ok || strcmp(buf, "CELLAR_DRIVE") != 0) return 5;
        puts("REAL_DRIVE_READ_PASS");
        return 0;
    }
    if (strcmp(argv[1], "font-present") == 0 || strcmp(argv[1], "font-absent") == 0) {
        HDC dc = GetDC(NULL);
        if (!dc) return 6;
        LOGFONTW request = {0};
        request.lfCharSet = DEFAULT_CHARSET;
        wcscpy(request.lfFaceName, L"Cellar Fixture Font");
        int found = 0;
        EnumFontFamiliesExW(dc, &request, font_callback, (LPARAM)&found, 0);
        ReleaseDC(NULL, dc);
        printf("CELLAR_FONT_PRESENT=%d\n", found);
        return found != (strcmp(argv[1], "font-present") == 0);
    }
    return 2;
}
