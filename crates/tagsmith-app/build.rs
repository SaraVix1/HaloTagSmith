//! Embeds the app icon and name into the Windows executable. Explorer, the
//! taskbar and the shortcuts the installers make all take their icon from it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/icon.ico");
        // Otherwise both come from the package: its description and "halo-tagsmith".
        res.set("FileDescription", "Halo Tagsmith");
        res.set("ProductName", "Halo Tagsmith");
        // Fail the build: a warning would let an app without its icon be released.
        res.compile().expect("embedding the icon in the executable");
    }
}
