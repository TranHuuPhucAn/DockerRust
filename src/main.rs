use std::io;

use tar::Builder;
use tempfile::NamedTempFile;
use sha2::{Sha256, Digest};
use serde::{Serialize, Deserialize};

#[derive(Serialize, Deserialize)]
struct LayerDescriptor {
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

    let (hash, size) = read_file_sha256_and_size("layer.tar")?;
    //println!("SHA256: {}, Size: {}", hash, size);

    let descriptor = LayerDescriptor {
        media_type: String::from("application/vnd.oci.image.layer.v1.tar"),
        hash,
        size,
    };
    
    store_archive(&descriptor.hash)?;

    println!("{}", serde_json::to_string(&descriptor).unwrap());

    Ok(())
}

fn read_file_sha256_and_size(path: &str) -> io::Result<(String, usize)> {
    let file = std::fs::read(path)?;
    let size = file.len();
    let hash = format!("sha256:{}", hex::encode(Sha256::digest(&file)));
    Ok((hash, size))
}

fn store_archive(digest: &str) -> io::Result<()> {
    let source_path = "layer.tar";
    let digest_only = digest.split_once(':').ok_or(io::Error::new(io::ErrorKind::InvalidInput, "Invalid digest format"))?.1;
    let destination_path = format!("image/blobs/sha256/{}", digest_only);

    std::fs::create_dir_all("image/blobs/sha256/")?;
    std::fs::copy(source_path, destination_path)?;
    Ok(())
}