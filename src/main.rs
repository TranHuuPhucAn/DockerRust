use std::io;

use tar::Builder;
use tempfile::NamedTempFile;
use sha2::{Sha256, Digest};
use serde::{Serialize, Deserialize};

#[derive(Serialize, Deserialize)]
struct Descriptor {
    #[serde(rename = "mediaType")]
    pub media_type: String,
    #[serde(rename = "digest")]
    pub hash: String,
    pub size: usize,
}

fn main() -> io::Result<()> {
    let mut output = NamedTempFile::new_in(".")?;
    let mut layer = Builder::new(output.as_file_mut());
    layer.follow_symlinks(false);
    layer.append_dir_all("app", "rootfs")?;
    layer.into_inner()?;

    output.persist("layer.tar").map_err(|error| error.error)?;

    //layer.tar
    let layer_descriptor = describe_and_store_archive("layer.tar", "application/vnd.oci.image.layer.v1.tar")?;

    //base.tar
    let base_descriptor = describe_and_store_archive("base.tar", "application/vnd.oci.image.layer.v1.tar")?;

    //Serialize the descriptor to JSON 
    let config_json = serde_json::json!({
        "os": "linux",
        "architecture": "arm64",
        "config": {
            "Entrypoint": ["/bin/sh", "/app/hello.sh"],
            "WorkingDir": "/app"
        },
        "rootfs": {
            "type": "layers",
            "diff_ids": [base_descriptor.hash, layer_descriptor.hash]
        },
    });
    std::fs::write("image-config.json", serde_json::to_string(&config_json).unwrap())?;

    let config_descriptor = describe_and_store_archive("image-config.json", "application/vnd.oci.image.config.v1+json")?;

    

    //assemble the manifest
    let manifest_json = serde_json::json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "config": config_descriptor,
        "layers": [
            base_descriptor,
            layer_descriptor
        ]
    });
    std::fs::write("manifest.json", serde_json::to_string(&manifest_json).unwrap())?;

    let manifest_descriptor = describe_and_store_archive("manifest.json", "application/vnd.oci.image.manifest.v1+json")?;


    let oci_layout = serde_json::json!({
        "imageLayoutVersion": "1.0.0"
    });
    std::fs::write("image/oci-layout", serde_json::to_string(&oci_layout).unwrap())?;

    let index_json = serde_json::json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.index.v1+json",
        "manifests": [
            manifest_descriptor
        ]
    });
    std::fs::write("image/index.json", serde_json::to_string(&index_json).unwrap())?;


    Ok(())
}

fn read_file_sha256_and_size(path: &str) -> io::Result<(String, usize)> {
    let file = std::fs::read(path)?;
    let size = file.len();
    let hash = format!("sha256:{}", hex::encode(Sha256::digest(&file)));
    Ok((hash, size))
}

fn store_archive(digest: &str, src_path: &str) -> io::Result<()> {

    if !std::path::Path::new(src_path).exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("Source file {} not found", src_path)));
    }  

    let digest_only = digest.split_once(':').ok_or(io::Error::new(io::ErrorKind::InvalidInput, "Invalid digest format"))?.1;
    let destination_path = format!("image/blobs/sha256/{}", digest_only);

    std::fs::create_dir_all("image/blobs/sha256/")?;
    std::fs::copy(src_path, destination_path)?;
    Ok(())
}

fn describe_and_store_archive(path: &str, media_type: &str) -> io::Result<Descriptor> {
    let (hash, size) = read_file_sha256_and_size(path)?;
    let descriptor = Descriptor {
        media_type: media_type.to_string(),
        hash,
        size,
    };
    store_archive(&descriptor.hash, path)?;
    Ok(descriptor)
}