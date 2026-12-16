use std::io;

use tar::Builder;
use tempfile::NamedTempFile;
use sha2::{Sha256, Digest};
use std::num::NonZeroU32;
use std::path::Path;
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
    
    let args: Vec<String> = std::env::args().collect();

    // Check if there is any argument passed
    if args.len() < 2 {
        default_run()?;
        return Ok(());
    }
    let query = &args[1];
    if query == "bundle" {
        if args.len() != 4 {
            eprintln!("Usage: bundle <image-dir> <bundle-dir>");
            std::process::exit(1);
        }
        bundle_run(&args[2], &args[3])?;
    }

    if query == "run" {
        let (bundle_dir, limit) = match &args[2..] {
            [bundle_dir] => (bundle_dir.as_str(), None),
            [bundle_dir, cgroup_dir, max_tasks] => {
                let cgroup_dir = std::path::Path::new(cgroup_dir);
                if !cgroup_dir.is_absolute() {
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, "cgroup-dir must be an absolute path"));
                }

                let max_tasks = max_tasks.parse::<NonZeroU32>().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "max-tasks must be a positive integer"))?;
                (bundle_dir.as_str(), Some((cgroup_dir, max_tasks)))
            }
            _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "Usage: run <bundle-dir> [<cgroup-dir> <max-tasks>]")),
        };
        run_run(bundle_dir, limit)?;

    }

    if query == "run-pid" {
        let (bundle_dir, limit) = match &args[2..] {
            [bundle_dir] => (bundle_dir.as_str(), None),
            [bundle_dir, cgroup_dir, max_tasks] => {
                let cgroup_dir = std::path::Path::new(cgroup_dir);
                if !cgroup_dir.is_absolute() {
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, "cgroup-dir must be an absolute path"));
                }

                let max_tasks = max_tasks.parse::<NonZeroU32>().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "max-tasks must be a positive integer"))?;
                (bundle_dir.as_str(), Some((cgroup_dir, max_tasks)))
            }
            _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "Usage: run-pid <bundle-dir> [<cgroup-dir> <max-tasks>]")),
        };
        run_run_pid(bundle_dir, limit)?;
    }
    Ok(())
}

fn default_run() -> io::Result<()> {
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

fn bundle_run(image_dir: &str, bundle_dir: &str) -> io::Result<()> {
    if !std::path::Path::new(image_dir).exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("Image directory {} not found", image_dir)));
    }
    std::fs::create_dir_all(bundle_dir)?;

    let index_json = path_to_json(&format!("{}/index.json", image_dir))?;

    let manifest_digest = &index_json["manifests"][0]["digest"].as_str().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Manifest digest not found"))?;
    let manifest_json = digest_to_json(manifest_digest, image_dir)?;


    let config_digest = &manifest_json["config"]["digest"].as_str().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Config digest not found"))?;
    let config_json = digest_to_json(config_digest, image_dir)?;

    let layers = manifest_json["layers"].as_array().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Layers not found"))?;
    for layer_descriptor in layers {
        let layer_digest = layer_descriptor["digest"].as_str().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Layer digest not found"))?;
        digest_to_tar(layer_digest, image_dir, bundle_dir)?;
    }

    let bundle_config_json = serde_json::json!({
        "ociVersion": "1.2.1",
        "root": {
            "path": "rootfs"
        },
        "process": {
            "user": {
                "uid": 0,
                "gid": 0
            },
            "args": config_json["config"]["Entrypoint"].as_array().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Entrypoint not found"))?.iter().map(|arg| arg.as_str().unwrap_or("").to_string()).collect::<Vec<String>>(),
            "cwd": config_json["config"]["WorkingDir"].as_str().ok_or(io::Error::new(io::ErrorKind::InvalidData, "WorkingDir not found"))?.to_string(),
        }
    });
    std::fs::write(format!("{}/config.json", bundle_dir), serde_json::to_string(&bundle_config_json).unwrap())?;

    Ok(())
}

fn run_run(bundle_dir: &str, limit: Option<(&Path, NonZeroU32)>) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        run_run_linux(bundle_dir, limit)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(io::Error::new(io::ErrorKind::Other, "run command is only supported on Linux"))
    }
}

fn run_run_pid(bundle_dir: &str, limit: Option<(&Path, NonZeroU32)>) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        run_run_pid_linux(bundle_dir, limit)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(io::Error::new(io::ErrorKind::Other, "run-pid command is only supported on Linux"))
    }
}

#[cfg(target_os = "linux")]
fn run_run_pid_linux(bundle_dir: &str, limit: Option<(&Path, NonZeroU32)>) -> io::Result<()> {
    let exe_path = std::env::current_exe()?;
    let exe_path_str = exe_path.to_str().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Executable path is not valid UTF-8"))?;

    nix::sched::unshare(nix::sched::CloneFlags::CLONE_NEWPID)?;

    let mut child = std::process::Command::new(exe_path_str);
    child.arg("run").arg(bundle_dir);
    if let Some((cgroup_dir, max_tasks)) = limit {
        child.arg(cgroup_dir).arg(max_tasks.to_string());
    }

    let status = child.status()?;

    if let Some(code) = status.code() {
        std::process::exit(code);
    } else {
        return Err(io::Error::new(io::ErrorKind::Other, "Child process terminated by signal"));
    }
}

#[cfg(target_os = "linux")]
fn run_run_linux(bundle_dir: &str, limit: Option<(&Path, NonZeroU32)>) -> io::Result<()> {
    use std::os::unix::process::CommandExt; 
    use nix::sched::CloneFlags;
    use std::io::Write;

    //get root.path, process.cwd and process.args.
    let bundle_config_json = path_to_json(&format!("{}/config.json", bundle_dir))?;
    let root_path = bundle_config_json["root"]["path"].as_str().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Root path not found"))?;
    let process_args = bundle_config_json["process"]["args"].as_array().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Process args not found"))?.iter().map(|arg| arg.as_str().unwrap_or("").to_string()).collect::<Vec<String>>();
    let process_cwd = bundle_config_json["process"]["cwd"].as_str().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Process cwd not found"))?;

    // Check that the argument array has a program and that the configured program and working directory are absolute paths for this exercise.
    if process_args.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "No program specified in process args"));
    }
    if !std::path::Path::new(&process_args[0]).is_absolute() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Program path is not absolute"));
    }
    if !std::path::Path::new(process_cwd).is_absolute() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Process cwd is not absolute"));
    }


    if let Some(value) = bundle_config_json.get("hostname") {
        let hostname = value.as_str().ok_or(io::Error::new(io::ErrorKind::InvalidData, "Hostname is not a string"))?;
        nix::sched::unshare(CloneFlags::CLONE_NEWUTS)?;
        nix::unistd::sethostname(hostname)?;
    }
    

    if let Some((cgroup_dir, max_tasks)) = limit {
        let cgroup_procs_path = cgroup_dir.join("cgroup.procs");
        let cgroup_pids_max_path = cgroup_dir.join("pids.max");

        let mut cgroup_procs_file = std::fs::OpenOptions::new()
        .write(true)
        .open(&cgroup_procs_path)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to open {}: {}", cgroup_procs_path.display(), e)))?;
        let mut cgroup_pids_max_file = std::fs::OpenOptions::new()
        .write(true)
        .open(&cgroup_pids_max_path)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to open {}: {}", cgroup_pids_max_path.display(), e)))?;
        cgroup_pids_max_file
        .write_all(max_tasks.get().to_string().as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to write to {}: {}", cgroup_pids_max_path.display(), e)))?;
        cgroup_procs_file
        .write_all(b"0")
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to write to {}: {}", cgroup_procs_path.display(), e)))?;
    }

    // Change the root directory to the bundle's rootfs path.
    let rootfs_path = std::path::Path::new(bundle_dir).join(root_path);
    nix::unistd::chroot(rootfs_path.as_path())?;

    std::env::set_current_dir(process_cwd)?;

    // build a Command with the first process.args value
    let mut command = std::process::Command::new(&process_args[0]);
    if process_args.len() > 1 {
        command.args(&process_args[1..]);
    }

    command.current_dir(process_cwd);


    Err(command.exec())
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

fn get_digest_no_sha256(digest: &str) -> io::Result<&str> {
    let outp = &digest.split_once(':').ok_or(io::Error::new(io::ErrorKind::InvalidInput, "Invalid digest format"))?.1;
    Ok(outp)
}

fn path_to_json(path: &str) -> io::Result<serde_json::Value> {
    let file = std::fs::File::open(path)?;
    let json: serde_json::Value = serde_json::from_reader(file)?;
    Ok(json)
}

fn digest_to_json(digest: &str, path: &str) -> io::Result<serde_json::Value> {
    let digest_no_sha256 = get_digest_no_sha256(digest)?;
    let json_path = format!("{}/blobs/sha256/{}", path, digest_no_sha256);
    Ok(path_to_json(&json_path)?)
}

fn digest_to_tar(digest: &str, digest_path: &str, save_path: &str) -> io::Result<()> {
    let digest_no_sha256 = get_digest_no_sha256(digest)?;
    let tar_path = format!("{}/blobs/sha256/{}", digest_path, digest_no_sha256);
    let tar_file = std::fs::File::open(tar_path)?;
    let mut archive = tar::Archive::new(tar_file);
    archive.unpack(format!("{}/rootfs", save_path))?;
    Ok(())
}