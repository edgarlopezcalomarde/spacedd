fn main() {
    // El icono ya compilado (lo genera assets/logo.py): el enlazador admite el .res tal cual.
    println!("cargo:rerun-if-changed=assets/spacedd.res");
    let root = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    println!("cargo:rustc-link-arg-bins={root}\\assets\\spacedd.res");
}
