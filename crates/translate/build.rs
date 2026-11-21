use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=LEITOR_DEPS");
    if std::env::var("CARGO_FEATURE_BERGAMOT").is_err() {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let deps = std::env::var("LEITOR_DEPS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| manifest.join("../../../leitor-deps"));
    let target = std::env::var("TARGET").unwrap();
    let flavor = if target.contains("android") { "android" } else { "host" };
    let lib = deps.join("out").join(flavor).join("lib");
    if !lib.join("libbergamot_shim.so").exists() {
        panic!(
            "libbergamot_shim.so não encontrada em {}; rode tools/build-bergamot.sh {flavor}",
            lib.display()
        );
    }
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=dylib=bergamot_shim");
    if flavor == "host" {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
    }
    println!("cargo:shim_dir={}", lib.display());
}
