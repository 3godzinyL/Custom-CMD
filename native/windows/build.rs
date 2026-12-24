fn main() {
    for f in ["process/process.cpp", "filesystem/filesystem.cpp", "interop/cmdk_native.h"] {
        println!("cargo:rerun-if-changed={f}");
    }
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    // Celowo bez biblioteki standardowej C++ i bez wyjątków: moduł nie dokłada
    // żadnej zależności DLL, a przez granicę ABI nie może przejść wyjątek.
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .cpp_link_stdlib(None)
        .flag_if_supported("-fno-exceptions")
        .flag_if_supported("-fno-rtti")
        .include("interop")
        .files(["process/process.cpp", "filesystem/filesystem.cpp"])
        .warnings(true)
        .compile("cmdk_native");
}
