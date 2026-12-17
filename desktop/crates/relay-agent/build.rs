fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/main.slint", config).expect("compiling Slint UI");

    // Windows: the exe's own icon (Explorer, taskbar pins, the installer's shortcuts).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=icons/icon.ico");
        // The resource compiler wants an absolute path to the icon.
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        let ico = std::path::Path::new(&dir).join("icons/icon.ico");
        let rc = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("relay.rc");
        let path = ico.display().to_string().replace('\\', "/");
        std::fs::write(&rc, format!("1 ICON \"{path}\"\n")).unwrap();
        embed_resource::compile(&rc, embed_resource::NONE)
            .manifest_optional()
            .expect("embedding the Windows icon");
    }
}
