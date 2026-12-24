# Untitled Mini v0.3 development status

This is an isolated, incomplete development snapshot, not a release candidate.
Rust 1.95 or newer, Cargo and an interactive terminal are required for building
and running from source. See the [README](README.md) for full installation steps:

```sh
cargo build --release --locked
./target/release/nexus-mini
```

On Windows, run `target\release\nexus-mini.exe` from a terminal. These
instructions are unverified on native Windows and macOS. A Windows x86_64
binary has been cross-built on Linux and tested under Wine, not native Windows.
Windows discovers a curated set of apps in known locations and Windows Terminal
on PATH; Start Menu, registry and Store discovery are not implemented. macOS
application discovery remains incomplete. GPU telemetry varies by platform. On Windows, stopping
an app terminates only the child process, and system signal handling and the
clock are incomplete. Terminal behavior, Unicode and restoration on Windows
and macOS still need real interactive testing. NVML and Linux AMD sysfs are
optional; availability of GPU metrics varies by platform.

## Optional local AI

On first launch the application presents manual setup guidance and can be used
without Ollama. It does not execute an installer. After explicit confirmation it can request a model download and show progress from the local Ollama API. Follow
[official Ollama installation instructions](https://ollama.com/download). Start
your local service, verify that you trust it, install a model with Ollama's own
CLI if desired, and press `r` in AI Chat. The connection is restricted to a
configured loopback HTTP endpoint, by default `http://127.0.0.1:11434`.

The [Ollama model registry](https://ollama.com/library/qwen3) listed sizes of
523 MB, 1.4 GB and 2.5 GB for qwen3:0.6b, 1.7b and 4b respectively when
checked. Sizes can change; actual disk and memory requirements are higher and
hardware compatibility has not been assessed. The displayed download progress is for the current layer. Cancellation closes the request after the current read returns; a stalled read can take up to 15 seconds. The server may retain partial layers. Available disk checks remain unavailable because the server model directory is not reliably discoverable.

## Verification and distribution

`.github/workflows/build.yml` defines a four-target test/build matrix and uploads
archives with SHA-256 files as CI artifacts only. It has not been run; runner
availability, builds, archives and checksums remain unverified. It does not
publish releases. OS smoke tests, code signing/notarization, release documentation,
and real download tests are required before public distribution.
Cargo dependencies are specified in Cargo.toml and pinned in Cargo.lock. Ollama
and models are separate optional software and are not bundled.
