fn main() {
    // the interface is part of the program: without this, a change in it alone would not build a new one
    println!("cargo:rerun-if-changed=ui/dist");
    tauri_build::build()
}
