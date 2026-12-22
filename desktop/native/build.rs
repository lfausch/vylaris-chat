fn main() {
    // Versionsnummer = Version des Servers, aus der die Releases entstehen.
    let version = std::fs::read_to_string("../../VERSION").unwrap_or_default();
    println!("cargo:rustc-env=CHAT_VERSION={}", version.trim().trim_start_matches('v'));
    println!("cargo:rerun-if-changed=../../VERSION");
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
