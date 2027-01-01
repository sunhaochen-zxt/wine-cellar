// SPDX-License-Identifier: GPL-3.0-only
#define _GNU_SOURCE
#include <ctype.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

static int *main_errno;
static void *worker(void *unused) {
    (void)unused;
    int *local=__errno_location();
    errno=ERANGE;
    return (void*)(uintptr_t)(local!=main_errno&&*local==ERANGE);
}
int main(void) {
    const unsigned short *b=*__ctype_b_loc();
    const int *l=*__ctype_tolower_loc(), *u=*__ctype_toupper_loc();
    int ctype=(b['A']==0xd508 && b['a']==0xd608 && b['0']==0xd808 &&
               b[' ']==0x6001 && b[0]==0x0002 && b[-128]==0 &&
               l['A']=='a' && u['a']=='A' && l[-1]==-1 && u[-128]==128);
    printf("guest_ctype=%s\n",ctype?"PASS":"FAIL");fflush(stdout);
    main_errno=__errno_location();
    int fd=open("/proc/self/cellar-abi-missing",O_RDONLY);
    int er=fd<0 && *main_errno==ENOENT;
    if(fd>=0) close(fd);
    errno=E2BIG;pthread_t t;void *result=NULL;
    int created=pthread_create(&t,NULL,worker,NULL)==0;
    int tls=created&&pthread_join(t,&result)==0&&result==(void*)1&&errno==E2BIG;
    // Assert's failure path is not invoked; this validates the export is resolvable.
    int assertion=dlsym(RTLD_DEFAULT,"__assert_fail")!=NULL;
    printf("guest_errno=%s\nguest_errno_tls=%s\nguest_assert_symbol=%s\n",
           er?"PASS":"FAIL",tls?"PASS":"FAIL",assertion?"PASS":"FAIL");
    int ok=ctype&&er&&tls&&assertion;
    printf("CELLAR_GLIBC_ABI=%s\n",ok?"PASS":"FAIL");return ok?0:1;
}
