#![cfg(target_os = "macos")]

#[path = "../build/native_outputs.rs"]
mod native_outputs;

use std::fs;

#[test]
fn restores_complete_outputs_and_leaves_local_files_intact_if_cache_changes() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("first.a");
    let metallib = temp.path().join("first.metallib");
    fs::write(&archive, b"archive").unwrap();
    fs::write(&metallib, b"metallib").unwrap();
    let cache = temp.path().join("shared");
    let restored_archive = temp.path().join("second/lib.a");
    let restored_metallib = temp.path().join("second/mlx.metallib");

    assert!(!native_outputs::restore(&cache, &restored_archive, &restored_metallib).unwrap());
    native_outputs::save(&cache, &archive, &metallib).unwrap();
    assert!(native_outputs::restore(&cache, &restored_archive, &restored_metallib).unwrap());
    assert_eq!(fs::read(&restored_archive).unwrap(), b"archive");
    assert_eq!(fs::read(&restored_metallib).unwrap(), b"metallib");

    fs::write(cache.join(native_outputs::SWIFT_ARCHIVE), b"damaged").unwrap();
    assert!(!native_outputs::restore(&cache, &restored_archive, &restored_metallib).unwrap());
    assert_eq!(fs::read(&restored_archive).unwrap(), b"archive");
    assert_eq!(fs::read(&restored_metallib).unwrap(), b"metallib");
}

#[test]
fn restores_the_text_processing_archive_only_when_built_with_that_trait() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join(native_outputs::SWIFT_ARCHIVE);
    let metallib = temp.path().join(native_outputs::METALLIB);
    let dependency = temp.path().join(native_outputs::TEXT_PROCESSING);
    fs::write(&archive, b"swift").unwrap();
    fs::write(&metallib, b"metal").unwrap();
    let without = temp.path().join("without");
    native_outputs::save(&without, &archive, &metallib).unwrap();
    fs::write(&dependency, b"nemo").unwrap();
    let with = temp.path().join("with");
    native_outputs::save(&with, &archive, &metallib).unwrap();

    fs::remove_file(&dependency).unwrap();
    assert!(native_outputs::restore(&with, &archive, &metallib).unwrap());
    assert_eq!(fs::read(&dependency).unwrap(), b"nemo");
    fs::write(with.join(native_outputs::TEXT_PROCESSING), b"corrupt").unwrap();
    assert!(!native_outputs::restore(&with, &archive, &metallib).unwrap());
    assert!(native_outputs::restore(&without, &archive, &metallib).unwrap());
    assert!(!dependency.exists());
}
