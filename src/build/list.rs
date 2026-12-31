use std::path::Path;

use fs_err as fs;
use walkdir::WalkDir;

use crate::{
    options::{COMPRESS_TYPES, MIN_COMPRESS_SIZE}, util::{
        compression::compress_brotli, route::{path_to_content_type, path_to_route}, sha256_digest,
    },
};

use super::file_asset::FileAsset;

/// List all assets in the given directory (recursively) and return a list of assets with metadata.
/// Skipped files are logged with `log`, included files with `log_file`.
pub(super) fn list_assets(
    base_path: &Path,
    embed: bool,
    log: fn(&str),
    log_file: fn(&str),
) -> Vec<FileAsset> {
    let mut assets: Vec<FileAsset> = WalkDir::new(base_path)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path().to_owned();
            let route = path_to_route(base_path, entry.path());

            let Ok(metadata) = entry.metadata() else {
                log(&format!(
                    "skipping file {route}, could not get file metadata"
                ));
                return None;
            };

            let original_size = metadata.len();

            // skip directories
            if !metadata.is_file() {
                return None;
            };

            // the generated code and the route need a UTF-8 path
            if entry.path().to_str().is_none() {
                log(&format!(
                    "skipping file {}: path is not valid UTF-8",
                    entry.path().display()
                ));
                return None;
            }

            // axum panics on these, even after `without_v07_checks`, once merged
            if route
                .split('/')
                .any(|segment| segment.starts_with([':', '*']))
            {
                log(&format!(
                    "skipping file {route}: axum does not route path segments starting with `:` or `*`"
                ));
                return None;
            }

            // skip empty
            if original_size == 0 {
                log(&format!("skipping file {route}: file empty"));
                return None;
            }

            let Some(content_type) = path_to_content_type(entry.path()) else {
                log(&format!(
                    "skipping file {route}, could not determine file extension"
                ));
                return None;
            };

            let should_compress = COMPRESS_TYPES.contains(&content_type.as_str())
                && metadata.len() >= MIN_COMPRESS_SIZE;

            // do not load assets into the binary in debug / development mode
            if !embed {
                log_file(&format!("including {route} (dynamically)"));

                return Some(FileAsset {
                    route,
                    path: path.to_owned(),
                    content_type,
                    etag: Default::default(),
                    compressed_bytes: None,
                    should_compress,
                });
            }

            let Ok(bytes) = fs::read(entry.path()) else {
                log(&format!("skipping file {route}: file is not readable"));
                return None;
            };

            let etag: String = sha256_digest(&bytes);
            let enable_compression = embed && should_compress && !cfg!(debug_assertions);

            let compressed_bytes = if enable_compression {
                compress_brotli(&bytes)
            } else {
                None
            };

            if let Some(compressed_size) = compressed_bytes.as_ref().map(|b| b.len()) {
                log_file(&format!(
                    "including {route} {original_size} -> {compressed_size} bytes (compressed)"
                ));
            } else {
                log_file(&format!(
                    "including {route} {original_size} bytes (uncompressed)"
                ));
            }

            Some(FileAsset {
                route: route.clone(),
                path: path.to_owned(),
                content_type,
                etag,
                compressed_bytes,
                should_compress,
            })
        })
        .collect();

    assets.sort();

    assets
}

#[cfg(all(test, unix))]
mod tests {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    use fs_err as fs;

    #[test]
    fn skips_unroutable_files() {
        let dir = std::env::temp_dir().join(format!("memory-serve-list-{}", std::process::id()));
        fs::create_dir_all(dir.join(":dir")).unwrap();
        for name in [
            OsStr::new("ok.css"),
            OsStr::new("a:b.css"),
            OsStr::new(":colon.css"),
            OsStr::new("*star.css"),
            OsStr::new(":dir/x.css"),
            OsStr::from_bytes(b"bad\xff.css"),
        ] {
            fs::write(dir.join(name), "x").unwrap();
        }

        let assets = super::list_assets(&dir, false, |_| {}, |_| {});
        fs::remove_dir_all(&dir).unwrap();

        let routes: Vec<&str> = assets.iter().map(|a| a.route.as_str()).collect();
        assert_eq!(routes, ["/a:b.css", "/ok.css"]);
    }
}
