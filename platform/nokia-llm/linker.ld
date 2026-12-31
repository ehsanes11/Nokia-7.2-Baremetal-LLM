ENTRY(_image_start)

SECTIONS
{
    /* Position-independent base 0: self-relocated at runtime in _entry from the
     * actual physical load address chosen by Nokia 7.2 ABL (verified 0x80080000). */
    . = 0x0;
    __image_start = .;

    .text.boot : { KEEP(*(.text.boot)) }
    .text : { *(.text .text.*) }
    .rodata : ALIGN(8) { *(.rodata .rodata.*) }

    .rela.dyn : ALIGN(8) {
        __rela_start = .;
        KEEP(*(.rela.dyn))
        KEEP(*(.rela.*))
        __rela_end = .;
    }

    .got : ALIGN(8) {
        *(.got)
        *(.got.plt)
    }

    .data.rel.ro : ALIGN(8) { *(.data.rel.ro .data.rel.ro.*) }
    .data : ALIGN(8) { *(.data .data.*) }
    __load_end = .;

    .bss (NOLOAD) : ALIGN(4096) {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    }

    . = ALIGN(4096);
    __image_end = .;
    __image_size = __image_end - __image_start;

    /DISCARD/ : {
        *(.comment)
        *(.note*)
        *(.eh_frame*)
        *(.interp)
        *(.dynamic)
        *(.dynsym)
        *(.dynstr)
        *(.hash)
        *(.gnu.hash)
    }
}
