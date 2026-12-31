fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icons/icon.ico").set("ProductName", "Datspin PDF").set("FileDescription", "Datspin PDF");
    r.compile().expect("the program's icon");
}
