// Intègre l'icône dans reemote.exe (Windows uniquement).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "Reemote");
        res.set("ProductName", "Reemote");
        res.compile().expect("ressources Windows");
    }
}
