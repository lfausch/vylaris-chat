use std::path::PathBuf;

fn main() {
    let version = std::fs::read_to_string("../../VERSION").unwrap_or_default();
    let version = version.trim().trim_start_matches('v').to_string();
    println!("cargo:rustc-env=CHAT_VERSION={version}");
    println!("cargo:rerun-if-changed=../../VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Die fertige App und der WebView2-Lader werden in das Setup eingebettet (siehe build.sh).
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    for name in ["VylarisChat.exe", "WebView2Loader.dll"] {
        let src = PathBuf::from("../dist/payload").join(name);
        println!("cargo:rerun-if-changed={}", src.display());
        std::fs::copy(&src, out.join(name)).unwrap_or_else(|e| panic!("{} fehlt, bitte build.sh verwenden: {e}", src.display()));
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../assets/app.ico");
    res.set("ProductName", "VylarisChat");
    res.set("FileDescription", "VylarisChat Setup");
    res.set_manifest(include_str!("../assets/app.manifest"));
    res.compile().expect("Windows-Ressourcen");
}
