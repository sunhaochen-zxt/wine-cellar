// SPDX-License-Identifier: GPL-3.0-only
// A deterministic Linux x86-64 guest; no Wine or host-state assumptions.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <pthread.h>
#include <stdatomic.h>
#include <emmintrin.h>

#ifndef __x86_64__
#error Build this guest as x86-64, never ARM64
#endif
static atomic_uint counter;
static _Thread_local volatile unsigned thread_id;
static volatile uint64_t seed = UINT64_C(0x123456789abcdef0);
static uint64_t mix(uint64_t x) {
    for (unsigned i = 0; i < 50000; ++i) {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        x *= UINT64_C(2685821657736338717);
    }
    return x;
}
static void *worker(void *arg) {
    thread_id = (unsigned)(uintptr_t)arg;
    for (unsigned i = 0; i < 2000; ++i)
        atomic_fetch_add_explicit(&counter, 1, memory_order_relaxed);
    return (void *)(uintptr_t)(thread_id + 10);
}
int main(int argc, char **argv) {
    puts("x86_main_entered=YES");
    fflush(stdout);
    const char *ev = getenv("CELLAR_TRANSLATOR_VALUE");
    int args = argc == 4 && !strcmp(argv[1], "with spaces") &&
        !strcmp(argv[2], "测试 🍷") && !strcmp(argv[3], "");
    int env = ev && !strcmp(ev, "x86 guest");
    uint64_t mixed = mix(seed);
    int arithmetic = mixed == UINT64_C(0x77d3893f42a8aee9);
    volatile int vector_seed = 17;
    __m128i a = _mm_set_epi32(vector_seed, 5, 2, 1);
    __m128i b = _mm_set_epi32(3, 4, 9, 10);
    int lanes[4];
    _mm_storeu_si128((__m128i *)lanes, _mm_add_epi32(a, b));
    int simd = lanes[0]==11 && lanes[1]==11 && lanes[2]==9 && lanes[3]==20;
    printf("x86_literal_args=%s\nx86_literal_env=%s\n", args?"PASS":"FAIL",env?"PASS":"FAIL");
    printf("x86_integer=%s (%016llx)\nx86_sse2=%s\n",arithmetic?"PASS":"FAIL",(unsigned long long)mixed,simd?"PASS":"FAIL");
    fflush(stdout);
    pthread_t threads[4];
    unsigned created = 0;
    for (; created < 4; ++created)
        if (pthread_create(&threads[created], NULL, worker,
              (void *)(uintptr_t)(created + 1))) break;
    int thread_pass = created == 4;
    for (unsigned i = 0; i < created; ++i) {
        void *value = NULL;
        if (pthread_join(threads[i], &value) || (uintptr_t)value != i+11)
            thread_pass = 0;
    }
    thread_pass = thread_pass && atomic_load(&counter) == 8000 && thread_id == 0;
    printf("x86_threads_tls_atomic=%s count=%u\n",thread_pass?"PASS":"FAIL",atomic_load(&counter));
    int ok = args && env && arithmetic && simd && thread_pass;
    printf("CELLAR_X86_64_GUEST=%s\n", ok?"PASS":"FAIL");
    return ok ? 0 : 1;
}
