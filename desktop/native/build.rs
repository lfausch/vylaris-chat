fn main() {
    let style = slint_build::CompilerConfiguration::new().with_style("fluent-light".into());
    slint_build::compile_with_config("ui/app.slint", style).expect("Oberfläche");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/app.ico");
        res.set("ProductName", "VylarisChat");
        res.set_manifest(include_str!("../assets/app.manifest"));
        res.compile().expect("Windows-Ressourcen");
    }
}
