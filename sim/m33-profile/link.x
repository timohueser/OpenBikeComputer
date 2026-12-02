MEMORY
{
  FLASH : ORIGIN = 0x00000000, LENGTH = 16M
  RAM   : ORIGIN = 0x20000000, LENGTH = 4M
}
ENTRY(_start)
SECTIONS
{
  .text : { *(.text .text.*) } > FLASH
  .rodata : { *(.rodata .rodata.*) } > FLASH
  .data : { *(.data .data.*) } > RAM
  .bss (NOLOAD) : { *(.bss .bss.*) *(COMMON) } > RAM
  /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) }
}
