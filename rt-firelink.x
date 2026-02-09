SECTIONS
{
  /* Custom section for RTOS/trace state placed in RTC fast memory. */
  .rt_firelink (NOLOAD) : ALIGN(4)
  {
    *(.rt_firelink .rt_firelink.*);
  } > RTC_FAST

  /* Keep defmt metadata so espflash can decode logs. */
  .defmt : ALIGN(4)
  {
    KEEP(*(.defmt .defmt.*));
  } > DROM
}
