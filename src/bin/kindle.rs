use std::env;
use std::path::{Path, PathBuf};

use reader::Result;
use reader::app::{run_probe, run_reader};

const USAGE: &str = "Usage: reader-kindle [--open <document> | --check-document <document> <new scratch directory>]";

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let first = args.next();
    if first
        .as_deref()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!("{USAGE}");
        return Ok(());
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--lookup-worker")) && args.len() == 0 {
        return reader::online_lookup::worker();
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--wiki-images-worker")) && args.len() == 0 {
        return reader::online_lookup::image_worker();
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--dictionary-download-worker"))
        && args.len() == 0
    {
        return reader::dictionary_catalog::worker();
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--ocr-model-download-worker"))
        && args.len() == 0
    {
        return reader::ocr_model_catalog::worker();
    }
    let home = env::var_os("PRIMITIVE_READER_HOME")
        .map_or_else(|| PathBuf::from("/mnt/us/reader"), PathBuf::from);
    let documents = env::var_os("PRIMITIVE_READER_DOCUMENTS")
        .map_or_else(|| PathBuf::from("/mnt/us/documents"), PathBuf::from);
    if first.as_deref() == Some(std::ffi::OsStr::new("--check-document")) {
        let document = args.next().map(PathBuf::from).ok_or(USAGE)?;
        let scratch = args.next().map(PathBuf::from).ok_or(USAGE)?;
        if args.next().is_some() {
            return Err(USAGE.into());
        }
        return reader::document_check::verify(
            &documents,
            &document,
            &scratch,
            reading_fonts(&home),
            true,
        );
    }
    if env::var_os("KL_NATIVE_APP_RUN").is_none() {
        return Err("Open Reader from PrimitiveOS Launcher".into());
    }
    if let Some(engine) = first
        .as_deref()
        .and_then(|arg| arg.to_str())
        .and_then(|arg| arg.parse().ok())
    {
        let book = args.next().map(PathBuf::from).ok_or(USAGE)?;
        let fonts = args.map(PathBuf::from).collect::<Vec<_>>();
        if fonts.is_empty() {
            return Err("Provide at least one reading font".into());
        }
        return run_probe(engine, book, fonts, &home);
    }
    let file = match first.as_deref() {
        None => None,
        Some(arg) if arg == "--open" => Some(args.next().map(PathBuf::from).ok_or(USAGE)?),
        _ => return Err(USAGE.into()),
    };
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    run_reader(&home, &documents, reading_fonts(&home), file.as_deref())
}

fn reading_fonts(home: &Path) -> Vec<PathBuf> {
    let directory = [
        home.join("fonts"),
        PathBuf::from("/var/tmp/kl/fonts"),
        PathBuf::from("/mnt/us/launcher/fonts"),
    ]
    .into_iter()
    .find(|directory| directory.join("NotoSans-Regular.ttf").is_file());
    directory
        .into_iter()
        .flat_map(|path| {
            [
                path.join("NotoSans-Regular.ttf"),
                path.join("NotoSans-Bold.ttf"),
            ]
        })
        .chain([
            home.join("fonts/NotoSansArabic-Regular.ttf"),
            PathBuf::from("/usr/java/lib/fonts/NotoNaskh-Regular.ttf"),
            PathBuf::from("/usr/java/lib/fonts/TBGothicMed_213.ttf"),
            PathBuf::from("/usr/java/lib/fonts/code2000.ttf"),
            // Bundled with Reader so private-use symbols used by real Kindle
            // books do not depend on optional KOReader or user font installs.
            home.join("fonts/PrimitiveSymbols.ttf"),
        ])
        .filter(|path| path.is_file())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn reader_home_fonts_are_loaded_after_launcher_fonts() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let home = std::env::temp_dir().join(format!(
            "primitive-reader-font-path-{}-{nonce}",
            std::process::id()
        ));
        let directory = home.join("fonts");
        fs::create_dir_all(&directory).unwrap();
        // The path resolver checks presence; these stand-ins avoid requiring
        // a real Launcher installation in the desktop test environment.
        fs::write(directory.join("NotoSans-Regular.ttf"), b"regular").unwrap();
        fs::write(directory.join("NotoSans-Bold.ttf"), b"bold").unwrap();
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
        fs::copy(
            assets.join("NotoSansArabic-Regular.ttf"),
            directory.join("NotoSansArabic-Regular.ttf"),
        )
        .unwrap();
        fs::copy(
            assets.join("PrimitiveSymbols.ttf"),
            directory.join("PrimitiveSymbols.ttf"),
        )
        .unwrap();

        let fonts = reading_fonts(&home);
        assert_eq!(fonts.first(), Some(&directory.join("NotoSans-Regular.ttf")));
        assert_eq!(fonts.get(1), Some(&directory.join("NotoSans-Bold.ttf")));
        assert_eq!(
            fonts.get(2),
            Some(&directory.join("NotoSansArabic-Regular.ttf"))
        );
        assert_eq!(fonts.last(), Some(&directory.join("PrimitiveSymbols.ttf")));
        fs::remove_dir_all(home).unwrap();
    }
}
