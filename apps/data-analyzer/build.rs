//! Puts the icon and what's known about the app in the program file, on Windows.

fn main() {
    println!("cargo::rerun-if-changed=icons/icon.ico");
    #[cfg(windows)]
    {
        // The version comes from Cargo.toml by itself.
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("icons/icon.ico")
            .set("ProductName", "Data Analyzer")
            .set("FileDescription", "Data Analyzer")
            .set("CompanyName", "n3rdw1z4rd")
            .set("LegalCopyright", "n3rdw1z4rd, AGPL version 3");
        resource.compile().expect("can't add the icon");
    }
}
