fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    let o = format!("{out}/res.o");
    let st = std::process::Command::new("x86_64-w64-mingw32-windres")
        .args(["res/app.rc", "-O", "coff", "-o", &o])
        .current_dir(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .status()
        .expect("windres");
    assert!(st.success());
    println!("cargo:rustc-link-arg={o}");
    println!("cargo:rerun-if-changed=res");
}
