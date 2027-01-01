// SPDX-License-Identifier: GPL-3.0-only
// Compare the Android fallback C-locale table against the actual glibc ABI.
#include <ctype.h>
#include <locale.h>
#include <stdio.h>
#include "android_glibc_ctype.h"
int main(void)
{
    if(!setlocale(LC_ALL, "C")) return 1;
    uint16_t classes[384]; int32_t lower[384], upper[384];
    init_guest_ctype_c(classes, lower, upper);
    const unsigned short *b=*__ctype_b_loc();
    const int *l=*__ctype_tolower_loc(), *u=*__ctype_toupper_loc();
    for(int i=-128;i<=255;i++) if(classes[i+128]!=b[i] || lower[i+128]!=l[i] || upper[i+128]!=u[i]) {
        fprintf(stderr,"ctype mismatch at %d: %04x/%04x %d/%d %d/%d\n",i,classes[i+128],b[i],lower[i+128],l[i],upper[i+128],u[i]);
        return 1;
    }
    puts("GLIBC_C_CTYPE_ALL_384_ENTRIES=PASS");
    return 0;
}
