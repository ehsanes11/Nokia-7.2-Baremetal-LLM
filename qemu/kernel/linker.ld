ENTRY(_image_start)

SECTIONS
{
    . = 0x40080000;
    __image_start = .;
    .text.boot : { KEEP(*(.text.boot)) }
    .text : { *(.text .text.*) }
    .rodata : ALIGN(8) { *(.rodata .rodata.*) }
    .data : ALIGN(8) { *(.data .data.*) }
    __load_end = .;
    .bss (NOLOAD) : ALIGN(16) {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    }
    __image_end = .;
    __image_size = __image_end - __image_start;

    /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) *(.interp) }
}
