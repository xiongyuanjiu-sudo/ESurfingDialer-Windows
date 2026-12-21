fn main() {
    // Keep build script minimal; Windows GUI subsystem is controlled via #![windows_subsystem] in main.rs.
    println!("cargo:rerun-if-changed=build.rs");
}
