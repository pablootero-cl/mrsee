fn main() {
    println!("cargo:rerun-if-changed=assets/MRSee.ico");

    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/MRSee.ico");
        if let Err(err) = res.compile() {
            panic!("Error al incrustar assets/MRSee.ico con winres: {err}");
        }
    }
}
