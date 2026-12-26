fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.png");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "RocaDub");
        res.set("FileDescription", "Doblador de subtítulos de videojuegos en tiempo real");
        res.compile().expect("No se pudo incrustar el icono en el ejecutable");
    }
}
