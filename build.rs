// Sous Windows, intègre l'icône de PlayNow dans playnow.exe (explorateur, barre des tâches,
// raccourcis). assets/playnow.ico se régénère avec `playnow --export-icon assets/playnow.ico`.
fn main() {
    println!("cargo:rerun-if-changed=assets/playnow.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/playnow.ico");
        res.set("ProductName", "PlayNow");
        res.set("FileDescription", "PlayNow");
        res.compile().expect("ressources Windows (icône)");
    }
}
