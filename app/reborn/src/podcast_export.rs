//! Export the subscriptions on an SD card as a portable OPML 2.0 file.
//! The exported file is stored alongside the podcast data so it can be copied
//! to another player or imported by another podcast application.

use reborn_core::podcasts::FOLDER;
use std::{
    fs,
    path::{Path, PathBuf},
};

const EXPORT_FILE: &str = "Subscriptions.opml";
const MAX_OPML_EXPORT_BYTES: usize = 1024 * 1024;

/// Write the current podcast subscriptions to Podcasts/Subscriptions.opml.
///
/// The Podcasts directory and destination must be regular files/directories,
/// not symlinks. The write is atomic so an interrupted export cannot leave a
/// truncated OPML file on the card.
pub fn export_opml(card: &Path) -> Result<PathBuf, String> {
    let directory = card.join(FOLDER);
    if !fs::symlink_metadata(&directory).is_ok_and(|metadata| metadata.file_type().is_dir()) {
        return Err("The Podcasts folder is unavailable or is not a regular directory".into());
    }

    let destination = directory.join(EXPORT_FILE);
    match fs::symlink_metadata(&destination) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => return Err("The OPML export destination is not a regular file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Couldn't inspect the OPML export destination: {error}")),
    }

    let shows = crate::podcasts::read_card(card).shows;
    let document = reborn_core::feed::opml_export(&shows);
    if document.len() > MAX_OPML_EXPORT_BYTES {
        return Err("The OPML export is larger than the supported size limit".into());
    }
    reborn_core::atomic_write(&destination, document.as_bytes())
        .map_err(|error| format!("Couldn't write the OPML export to the SD card: {error}"))?;
    Ok(destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const GARDEN: &str = "https://feeds.example.org/garden.xml";

    fn card(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("reborn-opml-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(FOLDER)).unwrap();
        root
    }

    fn add_show(root: &Path, folder: &str, title: &str, feed: &str) {
        let directory = root.join(FOLDER).join(folder);
        fs::create_dir_all(&directory).unwrap();
        let escaped_title = title.replace('&', "&amp;");
        let xml = format!(
            "<rss><channel><title>{escaped_title}</title><item><title>Episode</title><guid>{folder}-1</guid><enclosure url=\"https://media.example.org/{folder}.mp3\" length=\"20000\" type=\"audio/mpeg\"/></item></channel></rss>"
        );
        let show = reborn_core::feed::parse_rss(feed, &xml).unwrap();
        fs::write(
            directory.join(reborn_core::podcasts::INDEX_FILE),
            serde_json::to_vec(&show).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn exports_current_subscriptions_as_portable_opml() {
        let card = card("roundtrip");
        add_show(&card, "Garden", "Garden & Home", GARDEN);
        let path = export_opml(&card).unwrap();
        let document = fs::read_to_string(&path).unwrap();
        assert!(document.contains("Garden &amp; Home"));
        assert_eq!(reborn_core::feed::opml_urls(&document), [GARDEN]);
        assert_eq!(export_opml(&card).unwrap(), path);
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn export_deduplicates_repeated_feed_urls() {
        let card = card("duplicates");
        add_show(&card, "Garden", "Garden", GARDEN);
        add_show(&card, "Garden 2", "Garden Again", GARDEN);
        let path = export_opml(&card).unwrap();
        let document = fs::read_to_string(path).unwrap();
        assert_eq!(reborn_core::feed::opml_urls(&document), [GARDEN]);
        fs::remove_dir_all(card).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn export_rejects_a_symlink_destination_without_touching_its_target() {
        use std::os::unix::fs::symlink;

        let card = card("symlink");
        let outside = card.join("outside.opml");
        fs::write(&outside, "preserve this file").unwrap();
        symlink(&outside, card.join(FOLDER).join(EXPORT_FILE)).unwrap();

        assert!(export_opml(&card).is_err());
        assert_eq!(fs::read_to_string(outside).unwrap(), "preserve this file");
        fs::remove_dir_all(card).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn export_rejects_a_symlinked_podcasts_directory() {
        use std::os::unix::fs::symlink;

        let card = card("directory-symlink");
        let directory = card.join(FOLDER);
        fs::remove_dir_all(&directory).unwrap();
        let outside = card.join("outside");
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, &directory).unwrap();

        assert!(export_opml(&card).is_err());
        assert!(!outside.join(EXPORT_FILE).exists());
        fs::remove_dir_all(card).unwrap();
    }
}
