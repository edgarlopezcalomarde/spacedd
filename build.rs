fn main() {
    // El icono ya compilado (lo genera assets/logo.py): el enlazador admite el .res tal cual.
    println!("cargo:rerun-if-changed=assets/spacedd.res");
    let root = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    println!("cargo:rustc-link-arg-bins={root}\\assets\\spacedd.res");

    // Solo las usa la interfaz o la lectura de pestañas: así no las carga el programa en
    // segundo plano.
    for library in ["imm32", "oleaut32", "opengl32", "uiautomationcore", "uxtheme"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{library}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
}
