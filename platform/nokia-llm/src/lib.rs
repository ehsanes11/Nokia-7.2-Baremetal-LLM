#![no_std]

//! Bare-metal LLM runtime support modules for physical Nokia 7.2 (`DDV_sprout`,
//! Qualcomm SDM660).
//!
//! All hardware addresses and display parameters in this crate come directly
//! from verified live Nokia 7.2 telemetry and the handset's SDM660 DTB:
//! - Entry: `CurrentEL=1`, `M=0 C=0 I=0`, `x0=fdt_ptr`, `x1=x2=x3=0`
//! - Framebuffer: `0x9d40_0000` (`splash_region@9d400000`, 35 MiB), `1080×2340`,
//!   `Xrgb8888`, tight `stride = 4320`
//! - RAM: Bank 0 `0x8000_0000..0x1_0000_0000`, Bank 1 `0x1_0000_0000..0x1_fd8c_0000`
//! - SMP: `/psci` (`arm,psci-1.0`, `method="smc"`) and `/cpus/cpu@*` MPIDRs
//!   discovered dynamically from the live `x0` FDT.
//! - Internal eMMC: `/soc/sdhci@c0c4000` (`sdhc1`, `qcom,sdhci-msm-v5`, `hc_mem = 0x0c0c_4000`).

pub mod chat_ui;
pub mod fdt_smp;
pub mod ft8719;
pub mod gpt;
pub mod heap;
pub mod keyboard;
pub mod mmu;
pub mod model_store;
pub mod qup_spi;
pub mod sdhci;
pub mod smp;
pub mod timer;
