/* SPDX-License-Identifier: GPL-3.0-only */
/* Prefix-local Win32 process probe, built as an ordinary Windows program.
 * PIDs are Windows PIDs and must never be passed to Unix kill().
 */
#define _WIN32_WINNT 0x0600
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <tlhelp32.h>
#include <psapi.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>
#include <errno.h>
#include <limits.h>

static uint64_t ticks(FILETIME time) {
    return ((uint64_t)time.dwHighDateTime << 32) | time.dwLowDateTime;
}

static void json_wide(const wchar_t *value) {
    char utf8[4 * MAX_PATH + 4];
    int count = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, value, -1,
                                  utf8, sizeof(utf8), NULL, NULL);
    if (!count) { fputs("\"<unknown>\"", stdout); return; }
    putchar('"');
    for (int i = 0; i < count - 1; ++i) {
        unsigned char ch = (unsigned char)utf8[i];
        if (ch == '"' || ch == '\\') { putchar('\\'); putchar(ch); }
        else if (ch < 0x20) printf("\\u%04x", ch);
        else putchar(ch);
    }
    putchar('"');
}

static int protected_name(const wchar_t *name) {
    static const wchar_t *protected[] = {
        L"System", L"Registry", L"System Idle Process", L"services.exe",
        L"smss.exe", L"csrss.exe", L"wininit.exe", L"winlogon.exe",
        L"lsass.exe", L"svchost.exe", L"winedevice.exe", L"rpcss.exe",
        L"explorer.exe", L"wineboot.exe", L"conhost.exe", L"winedbg.exe",
        L"plugplay.exe", L"wine-cellar-winprobe.exe", L"winprobe.exe",
        L"tasklist.exe", L"taskkill.exe", L"start.exe", L"rundll32.exe",
        NULL
    };
    if (!name || !*name) return 1;
    for (int i = 0; protected[i]; i++) {
        if (_wcsicmp(name, protected[i]) == 0) return 1;
    }
    return 0;
}

static int list_processes(void) {
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) return 2;
    PROCESSENTRY32W entry = {0};
    entry.dwSize = sizeof(entry);
    if (!Process32FirstW(snapshot, &entry)) { CloseHandle(snapshot); return 3; }
    putchar('[');
    unsigned count = 0;
    do {
        if (count >= 1024) break;
        DWORD pid = entry.th32ProcessID;
        if (pid == GetCurrentProcessId()) continue;
        HANDLE query = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, FALSE, pid);
        if (!query) query = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        FILETIME created, exited, kernel, user;
        int has_times = query && GetProcessTimes(query, &created, &exited, &kernel, &user);
        PROCESS_MEMORY_COUNTERS memory = {0};
        memory.cb = sizeof(memory);
        int has_memory = query && GetProcessMemoryInfo(query, &memory, sizeof(memory));
        HANDLE terminate = NULL;
        if (has_times && pid > 4 && !protected_name(entry.szExeFile))
            terminate = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        if (count++) putchar(',');
        printf("{\"pid\":%lu,\"name\":", (unsigned long)pid);
        json_wide(entry.szExeFile);
        if (has_times) printf(",\"creation_time\":\"%llu\",\"cpu_millis\":%llu",
            (unsigned long long)ticks(created),
            (unsigned long long)((ticks(kernel) + ticks(user)) / 10000));
        else fputs(",\"creation_time\":null,\"cpu_millis\":null", stdout);
        if (has_memory) printf(",\"rss_bytes\":%llu", (unsigned long long)memory.WorkingSetSize);
        else fputs(",\"rss_bytes\":null", stdout);
        printf(",\"can_terminate\":%s}", terminate ? "true" : "false");
        if (terminate) CloseHandle(terminate);
        if (query) CloseHandle(query);
    } while (Process32NextW(snapshot, &entry));
    puts("]");
    CloseHandle(snapshot);
    return 0;
}

static int terminate_process(const wchar_t *pid_text, const wchar_t *identity_text) {
    wchar_t *end = NULL;
    errno = 0;
    unsigned long long pid = wcstoull(pid_text, &end, 10);
    if (errno || end == pid_text || *end || pid <= 4 || pid > UINT32_MAX ||
        pid == GetCurrentProcessId()) return 4;
    errno = 0;
    unsigned long long identity = wcstoull(identity_text, &end, 10);
    if (errno || end == identity_text || *end || !identity) return 4;
    // Identity check and termination use the SAME Windows handle; a recycled
    // PID cannot redirect the operation after the handle is acquired.
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
                                 FALSE, (DWORD)pid);
    if (!process) return 5;
    FILETIME created, exited, kernel, user;
    wchar_t image[32768];
    DWORD size = sizeof(image) / sizeof(image[0]);
    if (!GetProcessTimes(process, &created, &exited, &kernel, &user) ||
        ticks(created) != identity ||
        !QueryFullProcessImageNameW(process, 0, image, &size)) {
        CloseHandle(process); return 6;
    }
    const wchar_t *base = wcsrchr(image, L'\\');
    if (protected_name(base ? base + 1 : image)) { CloseHandle(process); return 7; }
    BOOL terminated = TerminateProcess(process, 1);
    CloseHandle(process);
    return terminated ? 0 : 8;
}

int wmain(int argc, wchar_t **argv) {
    if (argc == 2 && wcscmp(argv[1], L"list") == 0) return list_processes();
    if (argc == 4 && wcscmp(argv[1], L"terminate") == 0)
        return terminate_process(argv[2], argv[3]);
    return 1;
}
