fn main() {
    let proto_dir = "../../../proto";
    println!("cargo:rerun-if-changed={proto_dir}/relay.proto");
    prost_build::compile_protos(&[format!("{proto_dir}/relay.proto")], &[proto_dir])
        .expect("failed to compile proto/relay.proto (is protoc installed?)");
}
