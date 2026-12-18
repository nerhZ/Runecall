fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Rune's debug DirectComposition window setup needs more than the linker's default
    // 1 MiB main-thread stack on Windows. Reserve a comfortable 8 MiB stack.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
