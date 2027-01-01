// SPDX-License-Identifier: GPL-3.0-only
// A freestanding x86-64 diagnostic; no guest libc or dynamic loader required.
.section .text
.global _start
_start:
    mov $1, %eax
    mov $1, %edi
    lea msg(%rip), %rsi
    mov $msglen, %edx
    syscall
    cmp $msglen, %rax
    jne failed
    xor %edi, %edi
    jmp exit
failed:
    mov $1, %edi
exit:
    mov $60, %eax
    syscall
.section .rodata
msg: .ascii "CELLAR_X86_64_SYSCALL=PASS\n"
.set msglen, .-msg
.section .note.GNU-stack,"",@progbits
