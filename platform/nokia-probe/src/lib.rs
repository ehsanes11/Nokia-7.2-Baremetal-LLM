#![no_std]
#![forbid(unsafe_code)]

//! Read-only first-boot diagnostic logic for Nokia 7.2 (`DDV_sprout`).
//!
//! This library crate is strictly `#![no_std]` and `#![forbid(unsafe_code)]`:
//! it never touches physical addresses, MMIO, storage, clocks, PMIC, or
//! interrupts. The bare-metal entry binary (`src/main.rs`) performs only the
//! minimal AArch64 register reads and binds an explicitly configured
//! framebuffer slice before calling into these helpers.

pub mod display;
pub mod report;
