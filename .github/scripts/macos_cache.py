"""Compatibility boundaries for hosted macOS release builds."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

SONIQO = Path("crates/transcribe-soniqo")
PROFILE = Path("aarch64-apple-darwin/release/release")
ARCHIVE = "libsoniqo-swift.a"
METAL = "mlx.metallib"
TEXT = "libtext_processing_rs.a"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def file_hash(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def native_key(toolchain):
    # Include paths as well as contents. SwiftPM can derive module inputs from names.
    paths = [SONIQO / "Cargo.toml", SONIQO / "build.rs", Path(".cargo/config.toml")]
    paths.extend(
        SONIQO / "swift-lib" / name for name in ("Package.swift", "Package.resolved")
    )
    for directory in ("build", "swift-lib/src"):
        paths.extend(p for p in (SONIQO / directory).rglob("*") if p.is_file())
    sources = {str(p): file_hash(p) for p in sorted(paths)}
    linker = [
        pkg
        for pkg in Path("Cargo.lock").read_text().split("[[package]]")
        if 'name = "swift-rs"' in pkg.splitlines()
    ]
    if not linker or str(SONIQO / "swift-lib/Package.resolved") not in sources:
        raise ValueError("Missing Soniqo dependency pins")
    return digest(json.dumps([toolchain, str(PROFILE), sources, linker]).encode())


def keys():
    root = Path(os.environ["RUNNER_TEMP"]) / "build-metrics"
    root.mkdir(exist_ok=True)
    image = os.environ["ImageOS"] + "-" + os.environ["ImageVersion"]
    compiler = os.environ["NATIVE_TOOLCHAIN"].strip()
    toolchain = compiler + "\n" + os.environ["METAL_TOOLS"].strip()
    (root / "runner-image.txt").write_text(image + "\n")
    (root / "toolchain.txt").write_text(toolchain + "\n")
    supported = "native_outputs::TEXT_PROCESSING" in (SONIQO / "build.rs").read_text()
    shared = os.environ["LEGACY_LAYOUT"] != "true"
    layered = shared and supported
    # Older tags may retain SwiftPM databases and cannot rehydrate the resources.
    abi = digest((compiler if layered else toolchain + image).encode())
    with open(os.environ["GITHUB_ENV"], "a") as env:
        print(f"LOOFAH_RUST_ABI={abi}", file=env)
        if shared:
            print(f"CARGO_TARGET_DIR={Path.cwd() / 'target'}", file=env)
        if layered:
            print(f"LOOFAH_WORKSPACE_STAMPS={root.parent}/workspace-stamps", file=env)
            key = native_key(toolchain)
            print(
                f"LOOFAH_SONIQO_NATIVE_DIR={root.parent}/soniqo-native/{key}", file=env
            )
            print(f"LOOFAH_SONIQO_KEY={key}", file=env)
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        print(f"workspace-cache={str(layered).lower()}", file=output)
        if layered:
            print(f"native-key={key}", file=output)
    print(f"Image {image}, Rust ABI {abi}, Soniqo {key if layered else 'disabled'}")


def verify(profile):
    names = [ARCHIVE, METAL]
    if (profile / TEXT).exists():
        names.append(TEXT)
    if {p.name for p in profile.iterdir()} != {*names, "SHA256SUMS"}:
        raise ValueError("Incomplete or unexpected Soniqo outputs")
    hashes = {}
    for name in names:
        path = profile / name
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Invalid native file {path}")
        if name == METAL:
            with path.open("rb") as stream:
                if stream.read(4) != b"MTLB":
                    raise ValueError("Invalid Metal library")
        else:
            subprocess.run(["lipo", str(path), "-verify_arch", "arm64"], check=True)
        hashes[name] = file_hash(path)
    expected = "".join(f"{h}  {name}\n" for name, h in hashes.items())
    if (profile / "SHA256SUMS").read_text() != expected:
        raise ValueError("Invalid Soniqo checksums")
    return hashes


def workspace_stamps(directory):
    # Cargo compares source mtimes with dep-info. Preserve the actual checkout
    # time from the matching Cargo archive, never a fixed or git commit time.
    directory.mkdir(exist_ok=True)
    manifest = directory / "rust.json"
    previous = json.loads(manifest.read_text()) if manifest.exists() else {}
    current = {}
    restored = 0
    files = subprocess.check_output(
        ["git", "ls-files", "-z", "--", "crates/**/*.rs", "plugins/**/*.rs"]
    )
    for name in os.fsdecode(files).split("\0"):
        path = Path(name)
        if not name or path.is_symlink() or not path.is_file():
            continue
        checksum = file_hash(path)
        stamp = path.stat().st_mtime_ns
        if name in previous:
            old_checksum, old_stamp = previous[name]
            if checksum == old_checksum and 0 < old_stamp < stamp:
                os.utime(path, ns=(path.stat().st_atime_ns, old_stamp))
                stamp = old_stamp
                restored += 1
        current[name] = [checksum, stamp]
    manifest.write_text(json.dumps(current))
    print(f"Preserved timestamps for {restored}/{len(current)} Rust sources")


def check(phase):
    if "LOOFAH_SONIQO_NATIVE_DIR" not in os.environ:
        if os.environ.get("REQUIRE_NATIVE_CACHE") == "true":
            raise ValueError("These sources do not support verified Soniqo reuse")
        return
    root = Path(os.environ["LOOFAH_SONIQO_NATIVE_DIR"])
    metrics = Path(os.environ["RUNNER_TEMP"]) / "build-metrics"
    key = os.environ["LOOFAH_SONIQO_KEY"]
    if native_key((metrics / "toolchain.txt").read_text().rstrip()) != key:
        raise ValueError("Soniqo sources or dependency pins changed during build")
    build = Path(os.environ["CARGO_TARGET_DIR"]) / "release/build"
    if phase == "restored":
        workspace_stamps(Path(os.environ["LOOFAH_WORKSPACE_STAMPS"]))
        if not root.exists() and os.environ.get("REQUIRE_NATIVE_CACHE") != "true":
            print("Soniqo cache miss")
            return
        if (root / "identity").read_text() != key:
            raise ValueError("Wrong Soniqo cache identity")
    hashes = verify(root / PROFILE)
    if phase == "built":
        (root / "identity").write_text(key)
        # SwiftPM scratch databases reference image-specific SDK and module metadata.
        # Remove them before rust-cache's post step, after collecting timing reports.
        for scratch in build.glob("*/out/swift-rs"):
            shutil.rmtree(scratch)
    (metrics / f"soniqo-{phase}.json").write_text(json.dumps(hashes, indent=2))
    print(f"Soniqo {phase}: {hashes}")


if __name__ == "__main__":
    if sys.argv[1] == "keys":
        keys()
    else:
        check(sys.argv[1])
