fn main() {
    println!("cargo:rerun-if-changed=assets");
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("assets/riffle.ico", "1");
    r.set("ProductName", "Riffle").set("FileDescription", "Riffle");
    r.compile().expect("resources");
}
