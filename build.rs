// Links libreapi_cli, which is built with flux-sched.
//
// FLUX_SCHED_LIB_DIR names the directory that holds libreapi_cli.so. Without
// it, a flux-sched built in /opt/flux-sched is used if there is one, and
// otherwise the library is left to the linker's own search path.
use std::path::Path;

const DEFAULT_LIB_DIR: &str = "/opt/flux-sched/resource/reapi/bindings";

fn main() {
    println!("cargo:rerun-if-env-changed=FLUX_SCHED_LIB_DIR");
    println!("cargo:rerun-if-changed=build.rs");

    let dir = std::env::var("FLUX_SCHED_LIB_DIR").ok().or_else(|| {
        Path::new(DEFAULT_LIB_DIR)
            .join("libreapi_cli.so")
            .exists()
            .then(|| DEFAULT_LIB_DIR.to_string())
    });
    if let Some(dir) = dir {
        println!("cargo:rustc-link-search=native={dir}");
        // The run path is for this package's own tests. A program that
        // depends on the crate sets its own; the directory reaches its build
        // script as DEP_REAPI_CLI_LIB_DIR.
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
        println!("cargo:lib_dir={dir}");
    }
    println!("cargo:rustc-link-lib=dylib=reapi_cli");
}
