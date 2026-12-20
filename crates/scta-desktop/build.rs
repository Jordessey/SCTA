fn main() {
    println!("cargo:rerun-if-changed=assets/scta.rc");
    println!("cargo:rerun-if-changed=assets/scta.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/scta.rc", embed_resource::NONE)
            .manifest_required()
            .expect("could not embed the SCTA icon");
    }
}
