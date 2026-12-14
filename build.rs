fn main() {
    println!("cargo:rerun-if-changed=assets/model-quicklook.rc");
    println!("cargo:rerun-if-changed=assets/model-quicklook.ico");
    if std::env::var_os("CARGO_FEATURE_NATIVE").is_some() {
        embed_resource::compile_for(
            "assets/model-quicklook.rc",
            ["model-preview"],
            embed_resource::NONE,
        )
        .manifest_required()
        .expect("could not embed the application icon");
    }
}
