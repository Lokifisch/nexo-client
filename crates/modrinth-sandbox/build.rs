// Upstream builds a Java agent (auth proxy, file-dialog forwarding) with Gradle here and embeds it with
// `include_bytes!`. Nexo doesn't use that agent yet, and building it would put a JDK and Gradle into every
// build of the launcher, so this vendored copy embeds an empty jar instead. `minecraft.rs` only touches the
// bytes when a caller sets `sandbox_api_child`, which Nexo does not.
fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("SandboxAgent.jar"), []).expect("write placeholder jar");
    println!("cargo::rerun-if-changed=build.rs");
}
