/* EvoFlix kernel linker script.
 *
 * The kernel is linked at its physical load address (1 MiB) and entered
 * while the UEFI identity map is still active. A later slice moves the
 * kernel to a higher-half virtual address together with CR3 switching.
 */
OUTPUT_FORMAT(elf64-x86-64)
ENTRY(_start)

PHDRS
{
    text PT_LOAD FLAGS(5); /* R+X */
    rodata PT_LOAD FLAGS(4); /* R */
    data PT_LOAD FLAGS(6); /* R+W */
    bss PT_LOAD FLAGS(6); /* R+W */
}

SECTIONS
{
    . = 0x100000;

    __kernel_start = .;

    .text : ALIGN(4096)
    {
        *(.text._start)
        *(.text .text.*)
    } :text

    .rodata : ALIGN(4096)
    {
        *(.rodata .rodata.*)
    } :rodata

    .data : ALIGN(4096)
    {
        *(.data .data.*)
    } :data

    .bss : ALIGN(4096)
    {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        __bss_end = .;
    } :bss

    __kernel_end = .;

    /DISCARD/ :
    {
        *(.comment)
        *(.eh_frame)
        *(.note.gnu.property)
    }
}
