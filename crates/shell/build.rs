//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/dawnbar.ico")
        .set_manifest_file("res/dawnbar.manifest")
        .set("ProductName", "Dawnbar")
        .set("FileDescription", "Dawnbar")
        .set("CompanyName", "Dawnbar contributors")
        .set("OriginalFilename", "dawnbar.exe")
        .set("InternalName", "dawnbar")
        .set("LegalCopyright", "Smooth contributors and Dawnbar contributors, GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
