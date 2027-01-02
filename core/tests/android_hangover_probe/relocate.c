// SPDX-License-Identifier: GPL-3.0-only
// Relocate Wine's own canonical path calculation to its verified logical tree.
// No execve, posix_spawn, or Android security policy interception.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <errno.h>

char *realpath(const char *name,char *resolved){
    char *(*actual)(const char*,char*)=dlsym(RTLD_NEXT,"realpath");
    if(!actual){errno=ENOSYS;return NULL;}
    char *p=actual(name,NULL);if(!p)return NULL;
    const char *native=getenv("CELLAR_NATIVE_DIR"), *root=getenv("CELLAR_RUNTIME_ROOT");
    const char *logical=NULL;
    if(native&&root&&native[0]=='/'&&root[0]=='/'){
        size_t n=strlen(native);
        if(!strncmp(p,native,n)&&p[n]=='/'){
            const char *base=p+n+1;
            if(!strcmp(base,"libcellar_ho_wine.so"))logical="usr/opt/hangover-wine/bin/wine";
            else if(!strcmp(base,"libcellar_ho_wineserver.so"))logical="usr/opt/hangover-wine/bin/wineserver";
            else if(!strcmp(base,"libcellar_ho_unixwine.so"))logical="usr/opt/hangover-wine/lib/wine/aarch64-unix/wine";
            else if(!strcmp(base,"libcellar_ho_ntdll.so"))logical="usr/opt/hangover-wine/lib/wine/aarch64-unix/ntdll.so";
        }
    }
    if(logical){
        char *out=NULL;
        if(asprintf(&out,"%s/%s",root,logical)<0){free(p);errno=ENOMEM;return NULL;}
        free(p);p=out;
    }
    if(resolved){
        if(strlen(p)>=PATH_MAX){free(p);errno=ENAMETOOLONG;return NULL;}
        strcpy(resolved,p);free(p);return resolved;
    }
    return p;
}
