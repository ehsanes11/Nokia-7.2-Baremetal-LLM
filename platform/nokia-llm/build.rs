use std::env;

fn main() {
    println!("cargo:rerun-if-changed=linker.ld");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64")
        && env::var_os("CARGO_FEATURE_BAREMETAL").is_some()
    {
        let manifest = env::var("CARGO_MANIFEST_DIR").expect("manifest directory");
        println!("cargo:rustc-link-arg=-T{manifest}/linker.ld");
        println!("cargo:rustc-link-arg=--pie");
        println!("cargo:rustc-link-arg=-z");
        println!("cargo:rustc-link-arg=notext");
        println!("cargo:rustc-link-arg=--no-dynamic-linker");
        println!("cargo:rustc-link-arg=--gc-sections");
    }
}
