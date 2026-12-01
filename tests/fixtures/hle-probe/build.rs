fn main() {
    println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:hle-probe-delayed.dll");
    println!("cargo:rustc-link-lib=delayimp");
}
