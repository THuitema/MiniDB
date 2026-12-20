fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=proto/storage.proto");

    prost_build::compile_protos(
        &["proto/storage.proto", "proto/replication.proto"],
        &["proto"],
    )?;

    Ok(())
}