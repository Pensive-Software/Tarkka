//! Link settings a threaded plugin needs, which the plugin SDK sets for its plugins.

fn main() {
    // Shared memory must say how far it can grow.
    println!("cargo:rustc-link-arg=--max-memory=1073741824");
    // Analysis can recurse deeply, so the main thread's stack is larger than the usual 1 MiB.
    println!("cargo:rustc-link-arg=-zstack-size=8388608");
}
