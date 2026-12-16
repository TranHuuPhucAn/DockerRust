# DockerRust Container Lab

`container-lab` is a small Rust container engine for learning how OCI images become running containers. It packages the scripts in `rootfs/` into an OCI image, unpacks the image into a runtime bundle, and launches the bundle’s configured program on Linux.

Run the commands below from the directory containing this README and `Cargo.toml`. Use a Rust toolchain with Cargo and Edition 2024 support. You can build the image and prepare the bundle on macOS or Linux. Run the sample bundle on ARM64 Linux, such as an ARM64 Linux VM, because the image configuration and sample base filesystem target `linux/arm64`.

## Build the OCI image

`base.tar` is the image’s first layer. It contains a Linux ARM64 root filesystem with a working `/bin/sh`, which the container uses to run `/app/hello.sh`. Use an uncompressed tar archive with directories such as `bin/` at the archive root.

The builder looks for the exact filename `base.tar` the root directory. If you already have a suitable archive under another name, move it to the root directory and rename it to `base.tar`. I test this using one from an ARM64 BusyBox container. This command saves it directly as `base.tar`.

```sh
base_container=$(docker create --platform linux/arm64 busybox:1.37) &&
  docker export --output base.tar "$base_container" &&
  docker rm "$base_container"
```

Run the CLI with no subcommand to build the image.

```sh
cargo run --locked
```

The builder archives `rootfs/` under `/app` in the application layer, then writes the OCI image layout to `image/`. The image starts `/bin/sh /app/hello.sh` with `/app` as its working directory.

## Prepare a runtime bundle

```sh
cargo run --locked -- bundle image bundle
```

Use a fresh output directory for each bundle. The command unpacks the base and application layers in order into `bundle/rootfs/` and writes the startup settings to `bundle/config.json`. If you prepared the bundle on macOS, copy the entire `bundle/` directory to your Linux machine, preserving permissions and symlinks.

## Run the bundle on Linux

On ARM64 Linux, build the launcher from the root directory and run it with the privileges required by `chroot`. The example assumes `bundle/` is in the same directory as `Cargo.toml`.

```sh
cargo build --locked
sudo ./target/debug/container-lab run bundle
```

Use `run-pid` to give the app a new PID namespace. The app starts as PID 1 and the launcher forwards its exit code.

```sh
sudo ./target/debug/container-lab run-pid bundle
```

To set a private hostname, add a top-level `"hostname": "container-lab"` field to `bundle/config.json`.

Both `run` and `run-pid` accept an optional task limit. Replace `/absolute/path/to/cgroup` with an existing cgroup v2 directory that has writable `cgroup.procs` and `pids.max` files. The final argument is a positive integer.

```sh
sudo ./target/debug/container-lab run-pid bundle /absolute/path/to/cgroup 2
```
