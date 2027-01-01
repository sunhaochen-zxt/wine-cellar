/* SPDX-License-Identifier: GPL-3.0-only */
/* Disposable real-Wine fixture: create a native .lnk through IShellLinkW.
 * Run this executable from inside the managed drive_c, not through Z:.
 * It never opens or activates the newly created shortcut. */
#define COBJMACROS
#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif
#include <windows.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <objbase.h>
#include <stdio.h>
#include <wchar.h>

int wmain(void)
{
    WCHAR executable[MAX_PATH], working[MAX_PATH], programs[MAX_PATH], link[MAX_PATH];
    IShellLinkW *shell = NULL;
    IPersistFile *persist = NULL;
    HRESULT hr;
    DWORD length = GetModuleFileNameW(NULL, executable, MAX_PATH);
    if (!length || length >= MAX_PATH || executable[1] != L':' ||
        (executable[0] != L'C' && executable[0] != L'c')) return 2;
    wcscpy(working, executable);
    WCHAR *slash = wcsrchr(working, L'\\');
    if (!slash) return 3;
    *slash = 0;
    hr = SHGetFolderPathW(NULL, CSIDL_PROGRAMS | CSIDL_FLAG_CREATE, NULL,
                         SHGFP_TYPE_CURRENT, programs);
    if (FAILED(hr)) return 4;
    const WCHAR tail[] = L"\\Cellar Discovery Fixture.lnk";
    if (wcslen(programs) + wcslen(tail) >= MAX_PATH) return 5;
    wcscpy(link, programs);
    wcscat(link, tail);
    hr = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    if (FAILED(hr)) return 6;
    hr = CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER,
                          &IID_IShellLinkW, (void **)&shell);
    if (SUCCEEDED(hr)) hr = IShellLinkW_SetPath(shell, executable);
    if (SUCCEEDED(hr)) hr = IShellLinkW_SetDescription(shell, L"Wine-generated shortcut fixture");
    if (SUCCEEDED(hr)) hr = IShellLinkW_SetWorkingDirectory(shell, working);
    if (SUCCEEDED(hr)) hr = IShellLinkW_SetArguments(shell, L"--fixture \"two words\" \"\" \"literal;$(not executed)\"");
    if (SUCCEEDED(hr)) hr = IShellLinkW_SetIconLocation(shell, executable, 0);
    if (SUCCEEDED(hr)) hr = IShellLinkW_QueryInterface(shell, &IID_IPersistFile, (void **)&persist);
    if (SUCCEEDED(hr)) hr = IPersistFile_Save(persist, link, TRUE);
    if (persist) IPersistFile_Release(persist);
    if (shell) IShellLinkW_Release(shell);
    CoUninitialize();
    if (FAILED(hr)) {
        printf("CELLAR_LINK_FAILED %08lx\n", (unsigned long)hr);
        return 7;
    }
    printf("CELLAR_LINK_CREATED\n");
    return 0;
}
