//! Obsługiwane środowiska. Dodanie narzędzia = jeden wpis tutaj.
//! Progi `min` pochodzą z kalendarzy wsparcia (endoflife.date, stan na 2026-12-23).
use crate::{Probe::*, Spec};

const V: &[&str] = &["--version"];

pub const TOOLS: &[Spec] = &[
    // JavaScript
    Spec::new("node", "Node.js", "JavaScript", &["node"], Run(V))
        .known(&[r"%ProgramFiles%\nodejs\node.exe", r"%APPDATA%\nvm\v*\node.exe", r"%USERPROFILE%\scoop\apps\nodejs*\current\node.exe"])
        .min(&[22], "Node.js 21 i starsze nie są już wspierane (20.x do 2026-04-30).")
        .hint("winget install OpenJS.NodeJS.LTS"),
    Spec::new("npm", "npm", "JavaScript", &["npm"], Run(V)).launch("npm help"),
    Spec::new("pnpm", "pnpm", "JavaScript", &["pnpm"], Run(V)).known(&[r"%LOCALAPPDATA%\pnpm\pnpm.exe"]).launch("pnpm help").hint("npm i -g pnpm"),
    Spec::new("yarn", "Yarn", "JavaScript", &["yarn"], Run(V)).launch("yarn help").hint("npm i -g yarn"),
    Spec::new("bun", "Bun", "JavaScript", &["bun"], Run(V)).known(&[r"%USERPROFILE%\.bun\bin\bun.exe"]).launch("bun repl").hint("winget install Oven-sh.Bun"),
    Spec::new("deno", "Deno", "JavaScript", &["deno"], Run(V)).known(&[r"%USERPROFILE%\.deno\bin\deno.exe"]).hint("winget install DenoLand.Deno"),
    // Rust
    Spec::new("rustc", "rustc", "Rust", &["rustc"], Run(V)).known(&[r"%USERPROFILE%\.cargo\bin\rustc.exe"]).launch("rustc --version --verbose").hint("winget install Rustlang.Rustup"),
    Spec::new("cargo", "Cargo", "Rust", &["cargo"], Run(V)).known(&[r"%USERPROFILE%\.cargo\bin\cargo.exe"]).launch("cargo --list"),
    Spec::new("rustup", "rustup", "Rust", &["rustup"], Run(V)).known(&[r"%USERPROFILE%\.cargo\bin\rustup.exe"]).launch("rustup show"),
    // C/C++
    Spec::new("msvc", "MSVC", "C/C++", &["cl"], Run(&[]))
        .known(&[r"%ProgramFiles%\Microsoft Visual Studio\*\*\VC\Tools\MSVC\*\bin\Hostx64\x64\cl.exe", r"%ProgramFiles(x86)%\Microsoft Visual Studio\*\*\VC\Tools\MSVC\*\bin\Hostx64\x64\cl.exe"])
        .hint("winget install Microsoft.VisualStudio.2022.BuildTools"),
    Spec::new("gcc", "GCC", "C/C++", &["gcc"], Run(V)).known(&[r"C:\msys64\*64\bin\gcc.exe"]).launch("gcc --version"),
    Spec::new("clang", "Clang", "C/C++", &["clang"], Run(V)).known(&[r"%ProgramFiles%\LLVM\bin\clang.exe"]).launch("clang --version").hint("winget install LLVM.LLVM"),
    Spec::new("mingw", "MinGW-w64", "C/C++", &["x86_64-w64-mingw32-gcc", "mingw32-make"], Run(V))
        .known(&[r"C:\mingw64\bin\x86_64-w64-mingw32-gcc.exe", r"C:\msys64\*64\bin\x86_64-w64-mingw32-gcc.exe"]).launch("x86_64-w64-mingw32-gcc --version"),
    // Python
    Spec::new("python", "Python", "Python", &["python", "python3"], Run(V))
        .known(&[r"%LOCALAPPDATA%\Programs\Python\Python3*\python.exe", r"%ProgramFiles%\Python3*\python.exe"])
        .min(&[3, 11], "Python 3.10 i starsze nie są już wspierane (od października 2026).")
        .hint("winget install Python.Python.3.14"),
    Spec::new("pip", "pip", "Python", &["pip", "pip3"], Run(V)).launch("pip list"),
    Spec::new("uv", "uv", "Python", &["uv"], Run(V)).known(&[r"%USERPROFILE%\.local\bin\uv.exe"]).launch("uv help").hint("winget install astral-sh.uv"),
    Spec::new("conda", "Conda", "Python", &["conda"], Run(V))
        .known(&[r"%USERPROFILE%\miniconda3\Scripts\conda.exe", r"%USERPROFILE%\anaconda3\Scripts\conda.exe", r"%ProgramData%\miniconda3\Scripts\conda.exe"]).launch("conda info"),
    // .NET
    Spec::new("dotnet", ".NET SDK", ".NET", &["dotnet"], Run(V)).known(&[r"%ProgramFiles%\dotnet\dotnet.exe"])
        .min(&[10], ".NET 9 i starsze nie są już wspierane (od 2026-11-10).").launch("dotnet --info").hint("winget install Microsoft.DotNet.SDK.10"),
    // Java
    Spec::new("java", "JDK", "Java", &["javac"], Run(&["-version"]))
        .known(&[r"%JAVA_HOME%\bin\javac.exe", r"%ProgramFiles%\Java\*\bin\javac.exe", r"%ProgramFiles%\Eclipse Adoptium\*\bin\javac.exe", r"%ProgramFiles%\Microsoft\jdk-*\bin\javac.exe"])
        .launch("java -version").hint("winget install EclipseAdoptium.Temurin.21.JDK"),
    Spec::new("maven", "Maven", "Java", &["mvn"], Run(V)).launch("mvn --version"),
    Spec::new("gradle", "Gradle", "Java", &["gradle"], Run(V)).launch("gradle --version"),
    // Pozostałe języki
    Spec::new("go", "Go", "Go", &["go"], Run(&["version"])).known(&[r"%ProgramFiles%\Go\bin\go.exe"])
        .min(&[1, 26], "Go wspiera tylko dwa ostatnie wydania (1.26 i 1.27).").launch("go env").hint("winget install GoLang.Go"),
    Spec::new("php", "PHP", "PHP", &["php"], Run(V)).known(&[r"C:\php\php.exe", r"C:\xampp\php\php.exe"])
        .min(&[8, 2], "PHP 8.1 i starsze nie są już wspierane (od 2025-12-31).").launch("php -a"),
    Spec::new("composer", "Composer", "PHP", &["composer"], Run(V)).known(&[r"%ProgramData%\ComposerSetup\bin\composer.bat"]).launch("composer list"),
    Spec::new("ruby", "Ruby", "Ruby", &["ruby"], Run(V)).known(&[r"C:\Ruby*\bin\ruby.exe"])
        .min(&[3, 3], "Ruby 3.2 i starsze nie są już wspierane (od kwietnia 2026).").launch("irb").hint("winget install RubyInstallerTeam.RubyWithDevKit.3.4"),
    Spec::new("bundler", "Bundler", "Ruby", &["bundle"], Run(V)).launch("bundle help"),
    // DevOps
    Spec::new("docker", "Docker", "DevOps", &["docker"], Run(V)).known(&[r"%ProgramFiles%\Docker\Docker\resources\bin\docker.exe"]).launch("docker ps").hint("winget install Docker.DockerDesktop"),
    Spec::new("git", "Git", "DevOps", &["git"], Run(V)).known(&[r"%ProgramFiles%\Git\cmd\git.exe", r"%LOCALAPPDATA%\Programs\Git\cmd\git.exe"]).uninstall("Git").launch("git status").hint("winget install Git.Git"),
    Spec::new("wsl", "WSL", "DevOps", &["wsl"], RunLenient(V)).hint("wsl --install"),
    // Budowanie
    Spec::new("cmake", "CMake", "Build", &["cmake"], Run(V)).known(&[r"%ProgramFiles%\CMake\bin\cmake.exe"]).launch("cmake --help").hint("winget install Kitware.CMake"),
    Spec::new("ninja", "Ninja", "Build", &["ninja"], Run(V)).launch("ninja --version").hint("winget install Ninja-build.Ninja"),
    Spec::new("make", "Make", "Build", &["make", "mingw32-make"], Run(V)).known(&[r"C:\msys64\usr\bin\make.exe"]).launch("make --version"),
];
