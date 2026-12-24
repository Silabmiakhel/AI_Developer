fn main() {
    #[cfg(feature = "static")]
    static_link_faiss();
    #[cfg(not(feature = "static"))]
    println!("cargo:rustc-link-lib=faiss_c");
}

#[cfg(feature = "static")]
fn static_link_faiss() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    // Real OpenBLAS (valid BLAS + LAPACK implementation), vendored in model_core/native/openblas.
    let openblas_root = std::path::Path::new(&manifest_dir)
        .join("..")
        .join("..")
        .join("native")
        .join("openblas");
    let openblas_lib = openblas_root.join("lib").join("libopenblas.dll.a");
    assert!(
        openblas_lib.exists(),
        "real OpenBLAS import library not found at {:?}",
        openblas_lib
    );
    let blas_lib = openblas_lib.to_string_lossy().replace('\\', "/");
    let lapack_lib = blas_lib.clone();
    let mut cfg = cmake::Config::new("faiss");
    cfg.define("FAISS_ENABLE_C_API", "ON")
        .define("FAISS_ENABLE_MKL", "OFF")
        .define("BLAS_LIBRARIES", &blas_lib)
        .define("LAPACK_LIBRARIES", &lapack_lib)
        .define("CMAKE_C_FLAGS", "-ffunction-sections -fdata-sections -m64 -w -fpermissive -Wno-error")
        .define("CMAKE_CXX_FLAGS", "-ffunction-sections -fdata-sections -m64 -w -fpermissive -Wno-error")
        .define("BUILD_SHARED_LIBS", "OFF")
        .define("CMAKE_BUILD_TYPE", "Release")
        .define("FAISS_ENABLE_GPU", if cfg!(feature = "gpu") {
            "ON"
        } else {
            "OFF"
        })
        .define("FAISS_ENABLE_PYTHON", "OFF")
        .define("BUILD_TESTING", "OFF")
        .very_verbose(true);
    let dst = cfg.build();
    let faiss_location = dst.join("lib");
    let faiss_c_location = dst.join("build/c_api");
    println!(
        "cargo:rustc-link-search=native={}",
        faiss_location.display()
    );
    println!(
        "cargo:rustc-link-search=native={}",
        faiss_c_location.display()
    );
    println!("cargo:rustc-link-lib=static=faiss_c");
    println!("cargo:rustc-link-lib=static=faiss");
    println!(
        "cargo:rustc-link-search=native={}",
        openblas_root.join("lib").display()
    );
    link_cxx();
    println!("cargo:rustc-link-lib=gomp");
    // Link against genuine OpenBLAS (both BLAS and LAPACK symbols).
    println!("cargo:rustc-link-lib=dylib=openblas");
    println!("cargo:rerun-if-changed=../../native/openblas/lib/libopenblas.dll.a");
    println!("cargo:rerun-if-changed=../../native/openblas/bin/openblas.dll");

    // Windows resolves imported DLLs before main(), so copy the OpenBLAS runtime
    // DLLs next to the produced executable (OUT_DIR is <target>/<profile>/build/<pkg>/out).
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let exe_dir = out_dir.join("..").join("..").join("..");
    let bin_dir = openblas_root.join("bin");
    for dll in ["openblas.dll", "flang.dll", "flangrti.dll", "libomp.dll"] {
        let src = bin_dir.join(dll);
        if src.exists() {
            let _ = std::fs::copy(&src, exe_dir.join(dll));
        }
    }
    if cfg!(feature = "gpu") {
        let cuda_path = cuda_lib_path();
        println!("cargo:rustc-link-search=native={}/lib64", cuda_path);
        println!("cargo:rustc-link-lib=cudart");
        println!("cargo:rustc-link-lib=cublas");
    }
}

#[cfg(feature = "static")]
fn link_cxx() {
    let cxx = match std::env::var("CXXSTDLIB") {
        Ok(s) if s.is_empty() => None,
        Ok(s) => Some(s),
        Err(_) => {
            let target = std::env::var("TARGET").unwrap();
            if target.contains("msvc") {
                None
            } else if target.contains("apple")
                | target.contains("freebsd")
                | target.contains("openbsd")
            {
                Some("c++".to_string())
            } else {
                Some("stdc++".to_string())
            }
        }
    };
    if let Some(cxx) = cxx {
        println!("cargo:rustc-link-lib={}", cxx);
    }
}

#[cfg(feature = "static")]
fn cuda_lib_path() -> String {
    // look for CUDA_PATH in environment,
    // then CUDA_LIB_PATH,
    // then CUDA_INCLUDE_PATH
    if let Ok(cuda_path) = std::env::var("CUDA_PATH") {
        return cuda_path;
    }
    if let Ok(cuda_lib_path) = std::env::var("CUDA_LIB_PATH") {
        return cuda_lib_path;
    }
    if let Ok(cuda_include_path) = std::env::var("CUDA_INCLUDE_PATH") {
        return cuda_include_path;
    }

    panic!("Could not find CUDA: environment variables `CUDA_PATH`, `CUDA_LIB_PATH`, or `CUDA_INCLUDE_PATH` must be set");
}
