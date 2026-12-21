fn main() {
    let version = std::fs::read_to_string("../../VERSION").unwrap_or_default();
    let version = version.trim().trim_start_matches('v').to_string();
    println!("cargo:rustc-env=CHAT_VERSION={version}");
    println!("cargo:rerun-if-changed=../../VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/app.ico");
        res.set("ProductName", "VylarisChat");
        res.set("FileDescription", "VylarisChat");
        res.set_manifest(include_str!("../assets/app.manifest"));
        res.compile().expect("Windows-Ressourcen");
    }
}
