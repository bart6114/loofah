use std::{fs, io, path::Path, process::Command};

pub const SWIFT_ARCHIVE: &str = "libsoniqo-swift.a";
pub const METALLIB: &str = "mlx.metallib";
pub const TEXT_PROCESSING: &str = "libtext_processing_rs.a";
const OUTPUTS: [&str; 2] = [SWIFT_ARCHIVE, METALLIB];
const MANIFEST: &str = "SHA256SUMS";

pub fn restore(cache: &Path, archive: &Path, metallib: &Path) -> io::Result<bool> {
    let Ok(expected) = fs::read(cache.join(MANIFEST)) else {
        return Ok(false);
    };
    if checksums(cache)? != expected {
        return Ok(false);
    }
    for (name, destination) in OUTPUTS.into_iter().zip([archive, metallib]) {
        fs::create_dir_all(destination.parent().expect("native output has a parent"))?;
        fs::copy(cache.join(name), destination)?;
    }
    let text_processing = archive.with_file_name(TEXT_PROCESSING);
    if cache.join(TEXT_PROCESSING).is_file() {
        fs::copy(cache.join(TEXT_PROCESSING), text_processing)?;
    } else if text_processing.exists() {
        fs::remove_file(text_processing)?;
    }
    Ok(true)
}

pub fn save(cache: &Path, archive: &Path, metallib: &Path) -> io::Result<()> {
    if cache.exists() {
        return Ok(());
    }
    let parent = cache.parent().expect("native cache has a parent");
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    for (name, source) in OUTPUTS.into_iter().zip([archive, metallib]) {
        fs::copy(source, staging.path().join(name))?;
    }
    let text_processing = archive.with_file_name(TEXT_PROCESSING);
    if text_processing.is_file() {
        fs::copy(text_processing, staging.path().join(TEXT_PROCESSING))?;
    }
    fs::write(staging.path().join(MANIFEST), checksums(staging.path())?)?;
    fs::rename(staging.path(), cache).or_else(
        |error| {
            if cache.is_dir() { Ok(()) } else { Err(error) }
        },
    )
}

fn checksums(root: &Path) -> io::Result<Vec<u8>> {
    let mut outputs = OUTPUTS.to_vec();
    if root.join(TEXT_PROCESSING).exists() {
        outputs.push(TEXT_PROCESSING);
    }
    for name in &outputs {
        let metadata = fs::metadata(root.join(name))?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(io::Error::other(format!("invalid native output {name}")));
        }
    }
    let output = Command::new("shasum")
        .current_dir(root)
        .args(["-a", "256"])
        .args(outputs)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other("could not checksum Soniqo native outputs"));
    }
    Ok(output.stdout)
}
