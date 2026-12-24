//! Ikona i opis pliku widoczne w Eksploratorze oraz na pasku zadań.
fn main() {
    println!("cargo:rerun-if-changed=../../resources/cmdk.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../../resources/cmdk.ico").set("ProductName", "CMDK").set("FileDescription", "CMDK").set("OriginalFilename", "cmdk.exe");
    // Bez kompilatora zasobów program działa tak samo, tylko nie ma ikony.
    if let Err(e) = r.compile() {
        println!("cargo:warning=Brak ikony w cmdk.exe: {e}");
    }
}
