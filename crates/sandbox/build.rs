// The C runtime of Visual Studio goes into the program. A freshly installed Windows doesn't have it, and the program would
// not even start there. (The desktop app gets the same from Tauri.)
fn main() {
    static_vcruntime::metabuild();
}
