use std::{env, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from("../../proto");
    let schema = root.join("sc/game/telemetry/v1/api.proto");
    println!("cargo:rerun-if-changed=../../proto/sc");
    let mut config = tonic_prost_build::Config::new();
    config.protoc_executable(protoc_bin_vendored::protoc_bin_path()?);
    config.file_descriptor_set_path(PathBuf::from(env::var("OUT_DIR")?).join("sc.bin"));
    tonic_prost_build::configure()
        .server_mod_attribute(".", "#[cfg(test)]")
        .compile_with_config(config, &[schema], &[root])?;
    Ok(())
}
