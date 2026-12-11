fn main() {
    let variable = "FLY_HAPTICS_WIN_RESOURCE";
    println!("cargo:rerun-if-env-changed={variable}");
    if let Ok(resource) = std::env::var(variable) {
        println!("cargo:rerun-if-changed={resource}");
        println!("cargo:rustc-link-arg-bin=FLY-Haptics={resource}");
    }
}
