//! The podcast folder on the SD card and the worker that fills it: reading
//! the shows kept there, refreshing them from their feeds and downloading
//! episodes run on their own threads (a download can take minutes); the UI
//! thread sends jobs and drains replies each pass.
use reborn_core::podcasts::{
    self, feed_urls, folder_name, Episode, Show, FEEDS_FILE, FOLDER, INDEX_FILE, MARKER,
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, mpsc::{channel, Receiver, Sender}, Arc, Mutex},
};

/// How feeds and audio are fetched (curl on the player, fixtures in tests).
/// `plain_ok` allows plain HTTP for this address and its redirects.
pub trait Fetch {
    fn feed(&self, url: &str, plain_ok: bool) -> Result<Vec<u8>, String>;
    /// Writes the audio at `url` to `dest`.
    fn download(&self, url: &str, dest: &Path, plain_ok: bool, cancelled: &AtomicBool) -> Result<(), String>;
}

struct Curl;

impl Fetch for Curl {
    fn feed(&self, url: &str, plain_ok: bool) -> Result<Vec<u8>, String> {
        reborn_platform::podcast_fetch::feed(url, plain_ok)
    }
    fn download(&self, url: &str, dest: &Path, plain_ok: bool, cancelled: &AtomicBool) -> Result<(), String> {
        reborn_platform::podcast_fetch::download_cancellable(url, dest, plain_ok, cancelled)
    }
}

/// Tries `url` over HTTPS first (`podcasts::https_first`); the last
/// attempt's error is the one reported.
fn https_first<T>(
    url: &str,
    plain_ok: bool,
    mut get: impl FnMut(&str, bool) -> Result<T, String>,
) -> Result<T, String> {
    let mut result = Err("Not a web address".into());
    for address in podcasts::https_first(url, plain_ok) {
        result = get(&address, podcasts::is_plain_http(&address));
        if result.is_ok() {
            break;
        }
    }
    result
}

/// What the card holds: its shows and the episodes whose audio is there.
#[derive(Debug, Default)]
pub struct Card {
    pub shows: Vec<Show>,
    pub on_card: HashSet<String>,
}

/// Downloads smaller than this are error pages, not audio.
const MIN_AUDIO_BYTES: u64 = 16 * 1024;
/// Bound local metadata and directory enumeration on the low-memory player.
const MAX_FEED_LIST_BYTES: usize = 256 * 1024;
const MAX_OPML_BYTES: usize = 1024 * 1024;
const MAX_SHOW_INDEX_BYTES: usize = 2 * 1024 * 1024;
const MAX_FEEDS: usize = 100;
const MAX_SHOWS: usize = 100;

fn read_bounded(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

/// The feed addresses in `Podcasts/feeds.txt` and `Podcasts/*.opml`.
pub fn feeds(card: &Path) -> Vec<String> {
    let dir = card.join(FOLDER);
    let mut out = read_bounded(&dir.join(FEEDS_FILE), MAX_FEED_LIST_BYTES)
        .map(|b| feed_urls(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();
    out.truncate(MAX_FEEDS);
    let mut lists: Vec<PathBuf> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("opml")))
        .take(MAX_FEEDS)
        .map(|entry| entry.path())
        .collect();
    lists.sort();
    for list in lists {
        if out.len() >= MAX_FEEDS { break; }
        let Some(bytes) = read_bounded(&list, MAX_OPML_BYTES) else { continue; };
        for url in reborn_core::feed::opml_urls(&String::from_utf8_lossy(&bytes)) {
            if !out.contains(&url) && out.len() < MAX_FEEDS {
                out.push(url);
            }
        }
    }
    out
}

/// The shows kept on the card (those of the feed list first, in its order)
/// and which episodes' audio is there.
pub fn read_card(card: &Path) -> Card {
    let dir = card.join(FOLDER);
    if !safe_directory(&dir) {
        return Card::default();
    }
    let mut shows: Vec<Show> = vec![];
    let mut on_card = HashSet::new();
    for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
        if shows.len() >= MAX_SHOWS { break; }
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) { continue; }
        let Some(bytes) = read_bounded(&entry.path().join(INDEX_FILE), MAX_SHOW_INDEX_BYTES) else {
            continue;
        };
        let Ok(mut show) = serde_json::from_slice::<Show>(&bytes) else {
            continue;
        };
        show.episodes
            .retain(|episode| podcasts::valid_episode_id(&episode.id));
        show.episodes.truncate(reborn_core::podcasts::MAX_EPISODES);
        let folder_name = entry.file_name().to_string_lossy().into_owned();
        if !valid_show_folder(&folder_name) {
            continue;
        }
        show.folder = folder_name;
        let files: HashSet<String> = fs::read_dir(entry.path())
            .into_iter()
            .flatten()
            .flatten()
            .take(reborn_core::podcasts::MAX_EPISODES * 3)
            .filter_map(|file| {
                file.file_type()
                    .ok()
                    .filter(|kind| kind.is_file())
                    .map(|_| file.file_name().to_string_lossy().into_owned())
            })
            .collect();
        on_card.extend(
            show.episodes
                .iter()
                .filter(|e| files.contains(&e.file_name()))
                .map(|e| e.id.clone()),
        );
        shows.push(show);
    }
    let order = feeds(card);
    shows.sort_by_key(|s| (
        order.iter().position(|f| *f == s.feed).unwrap_or(usize::MAX),
        s.title.to_lowercase(),
    ));
    Card { shows, on_card }
}

/// The podcast folder, with the marker that keeps its audio out of Songs.
fn safe_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_dir() && !metadata.file_type().is_symlink()
    })
}

fn valid_show_folder(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 240
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.chars().any(char::is_control)
}

fn folder(card: &Path) -> Result<PathBuf, String> {
    let dir = card.join(FOLDER);
    match fs::symlink_metadata(&dir) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err("The Podcasts path isn't a normal folder".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(&dir)
                .map_err(|e| format!("Couldn't make the Podcasts folder: {e}"))?;
        }
        Err(error) => return Err(format!("Couldn't inspect the Podcasts folder: {error}")),
    }
    let marker = dir.join(MARKER);
    match fs::symlink_metadata(&marker) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err("The Podcasts marker must be a normal file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::write(
                &marker,
                b"Kept by Reborn: these episodes are listed under Podcasts, not Songs.\n",
            )
            .map_err(|e| e.to_string())?;
        }
        Err(error) => return Err(format!("Couldn't inspect the Podcasts marker: {error}")),
    }
    Ok(dir)
}

fn show_directory(card: &Path, name: &str, create: bool) -> Result<PathBuf, String> {
    if !valid_show_folder(name) {
        return Err("Invalid podcast show folder".into());
    }
    let root = folder(card)?;
    let dir = root.join(name);
    match fs::symlink_metadata(&dir) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(dir),
        Ok(_) => Err("The podcast show path isn't a normal folder".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
            fs::create_dir(&dir).map_err(|e| format!("Couldn't make the podcast folder: {e}"))?;
            Ok(dir)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err("The podcast show folder is missing".into())
        }
        Err(error) => Err(format!("Couldn't inspect the podcast show folder: {error}")),
    }
}

pub(crate) fn existing_show_directory(card: &Path, name: &str) -> Option<PathBuf> {
    if !valid_show_folder(name) {
        return None;
    }
    let root = card.join(FOLDER);
    if !safe_directory(&root) {
        return None;
    }
    let dir = root.join(name);
    safe_directory(&dir).then_some(dir)
}

/// Reads every listed feed and writes each show's index; shows already on
/// the card keep their folder and the episodes still there. Returns the
/// card as it is now and the feeds that could not be read.
pub fn refresh(card: &Path, fetch: &dyn Fetch) -> Result<(Card, Vec<String>), String> {
    let urls = feeds(card);
    if urls.is_empty() {
        return Err("No feeds in Podcasts/feeds.txt".into());
    }
    let dir = folder(card)?;
    let before = read_card(card);
    let mut taken: Vec<String> = before.shows.iter().map(|s| s.folder.clone()).collect();
    let mut failed = vec![];
    let mut first_error = None;
    for url in &urls {
        // The show keeps the address as listed (its episode ids depend on it).
        let fresh = https_first(url, podcasts::is_plain_http(url), |u, plain| {
            fetch.feed(u, plain)
        })
        .and_then(|bytes| reborn_core::feed::parse_rss(url, &String::from_utf8_lossy(&bytes)));
        let fresh = match fresh {
            Ok(show) => show,
            Err(e) => {
                first_error.get_or_insert(e);
                failed.push(url.clone());
                continue;
            }
        };
        let show = match before.shows.iter().find(|s| s.feed == *url) {
            Some(old) => old.refreshed(fresh, |id| before.on_card.contains(id)),
            None => {
                let names: Vec<&str> = taken.iter().map(String::as_str).collect();
                let folder = folder_name(&fresh.title, &names);
                taken.push(folder.clone());
                Show { folder, ..fresh }
            }
        };
        let bytes = serde_json::to_vec(&show).map_err(|e| e.to_string())?;
        reborn_core::atomic_write(&dir.join(&show.folder).join(INDEX_FILE), &bytes)
            .map_err(|e| format!("Couldn't write to the SD card: {e}"))?;
    }
    if failed.len() == urls.len() {
        return Err(first_error.unwrap_or_default());
    }
    Ok((read_card(card), failed))
}

/// Downloads an episode into its show's folder through a `.part` file
/// (`started` learns its path, for progress), renamed when complete. The
/// audio comes over HTTPS, or as written over plain HTTP when the show's
/// feed is listed as `http://`.
pub fn download(
    card: &Path,
    show_folder: &str,
    feed: &str,
    episode: &Episode,
    fetch: &dyn Fetch,
    cancelled: &AtomicBool,
    started: impl FnOnce(&Path),
) -> Result<(), String> {
    if !podcasts::valid_episode_id(&episode.id) {
        return Err("Invalid podcast episode ID".into());
    }
    let dir = show_directory(card, show_folder, true)?;
    let name = episode.file_name();
    let dest = dir.join(&name);
    match fs::symlink_metadata(&dest) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            return Ok(());
        }
        Ok(_) => return Err("The episode destination isn't a normal file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Couldn't inspect the episode destination: {error}")),
    }
    let part = dir.join(format!("{name}.part"));
    let _ = fs::remove_file(&part);
    started(&part);
    let plain_ok = podcasts::is_plain_http(feed);
    let fetched = https_first(&episode.url, plain_ok, |u, plain| {
        let _ = fs::remove_file(&part);
        if cancelled.load(std::sync::atomic::Ordering::Acquire) { return Err("Download cancelled".into()); }
        fetch.download(u, &part, plain, cancelled)
    })
    .and_then(|()| {
        if cancelled.load(std::sync::atomic::Ordering::Acquire) { return Err("Download cancelled".into()); }
        let size = fs::metadata(&part).map_or(0, |m| m.len());
        if size < MIN_AUDIO_BYTES {
            return Err("The download was empty".into());
        }
        fs::rename(&part, &dest).map_err(|e| e.to_string())
    });
    if fetched.is_err() {
        let _ = fs::remove_file(&part);
    }
    fetched
}

/// Deletes an episode's audio (and any partial download) from the card.
pub fn delete(card: &Path, show_folder: &str, episode: &Episode) {
    if !podcasts::valid_episode_id(&episode.id) {
        return;
    }
    let Some(dir) = existing_show_directory(card, show_folder) else {
        return;
    };
    let name = episode.file_name();
    let _ = fs::remove_file(dir.join(format!("{name}.part")));
    let _ = fs::remove_file(dir.join(name));
}

pub enum Reply {
    /// The card at this path was read.
    Read(PathBuf, Card),
    Refreshed(PathBuf, Result<(Card, Vec<String>), String>),
    /// A download began; its partial file grows at this path.
    Started {
        id: String,
        part: PathBuf,
    },
    Downloaded {
        id: String,
        result: Result<(), String>,
    },
}

enum FeedJob {
    Read(PathBuf),
    Refresh(PathBuf),
}

struct DownloadJob {
    card: PathBuf,
    folder: String,
    feed: String,
    episode: Episode,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
struct DownloadControl {
    tokens: HashMap<String, Arc<AtomicBool>>,
}

pub struct Worker {
    feeds: Sender<FeedJob>,
    downloads: Sender<DownloadJob>,
    download_control: Arc<Mutex<DownloadControl>>,
    pub replies: Receiver<Reply>,
}

impl Worker {
    pub fn spawn() -> Result<Self, std::io::Error> {
        let (reply, replies) = channel();
        let (feeds, feed_jobs) = channel::<FeedJob>();
        let (downloads, download_jobs) = channel::<DownloadJob>();
        let download_control = Arc::new(Mutex::new(DownloadControl::default()));
        let worker_control = Arc::clone(&download_control);
        let tx = reply.clone();
        std::thread::Builder::new()
            .name("podcast-feeds".into())
            .spawn(move || {
                reborn_platform::lower_thread_priority();
                while let Ok(job) = feed_jobs.recv() {
                    let sent = match job {
                        FeedJob::Read(card) => {
                            let read = read_card(&card);
                            tx.send(Reply::Read(card, read))
                        }
                        FeedJob::Refresh(card) => {
                            let result = refresh(&card, &Curl);
                            tx.send(Reply::Refreshed(card, result))
                        }
                    };
                    if sent.is_err() {
                        break;
                    }
                }
            })?;
        std::thread::Builder::new()
            .name("podcast-download".into())
            .spawn(move || {
                reborn_platform::lower_thread_priority();
                while let Ok(job) = download_jobs.recv() {
                    let id = job.episode.id.clone();
                    let cancelled = Arc::clone(&job.cancelled);
                    let mut result = if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                        Err("Download cancelled".into())
                    } else {
                        download(
                            &job.card,
                            &job.folder,
                            &job.feed,
                            &job.episode,
                            &Curl,
                            &cancelled,
                            |part| {
                                let _ = reply.send(Reply::Started {
                                    id: id.clone(),
                                    part: part.to_owned(),
                                });
                            },
                        )
                    };
                    // Close the tiny check/rename race: if cancellation
                    // arrived while the final rename was in flight, remove
                    // the just-published file before reporting completion.
                    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                        delete(&job.card, &job.folder, &job.episode);
                        result = Err("Download cancelled".into());
                    }
                    if let Ok(mut control) = worker_control.lock() {
                        if control.tokens.get(&id).is_some_and(|token| Arc::ptr_eq(token, &cancelled)) {
                            control.tokens.remove(&id);
                        }
                    }
                    if reply.send(Reply::Downloaded { id, result }).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            feeds,
            downloads,
            download_control,
            replies,
        })
    }

    pub fn read(&self, card: PathBuf) -> bool {
        self.feeds.send(FeedJob::Read(card)).is_ok()
    }

    pub fn refresh(&self, card: PathBuf) -> bool {
        self.feeds.send(FeedJob::Refresh(card)).is_ok()
    }

    pub fn cancel_download(&self, id: &str) {
        if let Ok(control) = self.download_control.lock() {
            if let Some(flag) = control.tokens.get(id) {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
        }
    }

    pub fn download(&self, card: PathBuf, show: &Show, episode: Episode) -> bool {
        let id = episode.id.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let job = DownloadJob {
            card,
            folder: show.folder.clone(),
            feed: show.feed.clone(),
            episode,
            cancelled: Arc::clone(&cancelled),
        };
        let Ok(mut control) = self.download_control.lock() else { return false; };
        // An episode ID is the cancellation key. Never let a second queued
        // request replace the first job's token and make it uncancellable.
        if control.tokens.contains_key(&id) {
            return false;
        }
        control.tokens.insert(id.clone(), cancelled);
        if self.downloads.send(job).is_err() {
            control.tokens.remove(&id);
            return false;
        }
        true
    }
}

/// Where listening and downloads are kept between runs.
pub fn state_path(root: &Path) -> PathBuf {
    root.join("state/podcasts.json")
}

const MAX_PODCAST_STATE_BYTES: usize = 1024 * 1024;

pub fn load_state(root: &Path) -> podcasts::PodcastState {
    use std::io::Read;
    let mut bytes = Vec::new();
    let Ok(file) = fs::File::open(state_path(root)) else { return podcasts::PodcastState::default(); };
    if file.take(MAX_PODCAST_STATE_BYTES as u64 + 1).read_to_end(&mut bytes).is_err()
        || bytes.len() > MAX_PODCAST_STATE_BYTES
    {
        return podcasts::PodcastState::default();
    }
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Atomically persists podcast listening, downloads and the independent speed setting.
pub fn save_state(root: &Path, state: &podcasts::PodcastState) -> Result<(), String> {
    fs::create_dir_all(root.join("state")).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(state).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_PODCAST_STATE_BYTES {
        return Err("Podcast listening state exceeds the 1 MiB safety limit".into());
    }
    reborn_core::atomic_write(&state_path(root), &bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};

    /// Feeds and audio from memory; records what was asked for.
    #[derive(Default)]
    struct Fixture {
        feeds: HashMap<String, String>,
        audio: HashMap<String, Vec<u8>>,
        asked: RefCell<Vec<String>>,
    }

    impl Fixture {
        /// Like curl's --proto: plain HTTP only when allowed.
        fn ask(&self, url: &str, plain_ok: bool) -> Result<(), String> {
            self.asked.borrow_mut().push(url.into());
            if podcasts::is_plain_http(url) && !plain_ok {
                return Err("Protocol not allowed".into());
            }
            Ok(())
        }
    }

    impl Fetch for Fixture {
        fn feed(&self, url: &str, plain_ok: bool) -> Result<Vec<u8>, String> {
            self.ask(url, plain_ok)?;
            self.feeds
                .get(url)
                .map(|f| f.clone().into_bytes())
                .ok_or_else(|| "The podcast's server refused the request".into())
        }
        fn download(&self, url: &str, dest: &Path, plain_ok: bool, cancelled: &AtomicBool) -> Result<(), String> {
            if cancelled.load(std::sync::atomic::Ordering::Acquire) { return Err("Download cancelled".into()); }
            self.ask(url, plain_ok)?;
            let bytes = self.audio.get(url).ok_or("No internet connection")?;
            fs::write(dest, bytes).map_err(|e| e.to_string())
        }
    }

    fn rss(title: &str, items: &[(&str, &str)]) -> String {
        let items: String = items
            .iter()
            .map(|(guid, date)| {
                format!(
                    "<item><title>{guid}</title><guid>{guid}</guid><pubDate>{date}</pubDate>\
                     <enclosure url=\"https://media.example.org/{guid}.mp3\" length=\"20000\" \
                     type=\"audio/mpeg\"/></item>"
                )
            })
            .collect();
        format!("<rss><channel><title>{title}</title>{items}</channel></rss>")
    }

    fn card(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("reborn-pod-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(FOLDER)).unwrap();
        dir
    }

    const GARDEN: &str = "https://feeds.example.org/garden.xml";
    const KITCHEN: &str = "https://feeds.example.org/kitchen.xml";

    #[test]
    fn feed_lists_come_from_feeds_txt_and_opml_files() {
        let card = card("lists");
        fs::write(
            card.join(FOLDER).join(FEEDS_FILE),
            format!("# shows\n{GARDEN}\n"),
        )
        .unwrap();
        fs::write(
            card.join(FOLDER).join("Exported.OPML"),
            format!("<opml><body><outline xmlUrl=\"{KITCHEN}\"/><outline xmlUrl=\"{GARDEN}\"/></body></opml>"),
        )
        .unwrap();
        assert_eq!(feeds(&card), [GARDEN, KITCHEN]);
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn local_feed_lists_opml_and_show_indexes_are_bounded() {
        let card = card("bounded-metadata");
        fs::write(card.join(FOLDER).join(FEEDS_FILE), vec![b'x'; MAX_FEED_LIST_BYTES + 1]).unwrap();
        assert!(feeds(&card).is_empty());
        fs::write(card.join(FOLDER).join(FEEDS_FILE), (0..MAX_FEEDS + 5)
            .map(|n| format!("https://feeds.example.org/{n}.xml\n")).collect::<String>()).unwrap();
        assert_eq!(feeds(&card).len(), MAX_FEEDS);
        fs::create_dir_all(card.join(FOLDER).join("Huge")).unwrap();
        fs::write(card.join(FOLDER).join("Huge").join(INDEX_FILE), vec![b'x'; MAX_SHOW_INDEX_BYTES + 1]).unwrap();
        assert!(read_card(&card).shows.is_empty());
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn a_refresh_writes_each_show_index_and_keeps_its_folder() {
        let card = card("refresh");
        assert!(refresh(&card, &Fixture::default()).is_err());
        fs::write(
            card.join(FOLDER).join(FEEDS_FILE),
            format!("{GARDEN}\n{KITCHEN}\nhttps://feeds.example.org/gone.xml\n"),
        )
        .unwrap();
        let mut fetch = Fixture::default();
        fetch.feeds.insert(
            GARDEN.into(),
            rss("Garden", &[("g1", "01 Oct 2025 00:00:00 GMT")]),
        );
        fetch.feeds.insert(
            KITCHEN.into(),
            rss("Kitchen", &[("k1", "02 Oct 2025 00:00:00 GMT")]),
        );
        let (now, failed) = refresh(&card, &fetch).unwrap();
        assert_eq!(failed, ["https://feeds.example.org/gone.xml"]);
        let folders: Vec<&str> = now.shows.iter().map(|s| s.folder.as_str()).collect();
        assert_eq!(folders, ["Garden", "Kitchen"]);
        assert!(card.join(FOLDER).join(MARKER).is_file());
        assert!(card.join(FOLDER).join("Garden").join(INDEX_FILE).is_file());
        // The show renames itself and drops g1 while its audio is on the
        // card: same folder, g1 kept.
        let g1 = now.shows[0].episodes[0].clone();
        fs::write(card.join(FOLDER).join("Garden").join(g1.file_name()), b"x").unwrap();
        fetch.feeds.insert(
            GARDEN.into(),
            rss("The Garden", &[("g2", "08 Oct 2025 00:00:00 GMT")]),
        );
        let (now, _) = refresh(&card, &fetch).unwrap();
        let garden = &now.shows[0];
        assert_eq!(
            (garden.folder.as_str(), garden.title.as_str()),
            ("Garden", "The Garden")
        );
        let titles: Vec<&str> = garden.episodes.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["g2", "g1"]);
        assert!(now.on_card.contains(&g1.id));
        assert_eq!(read_card(&card).shows.len(), 2);
        // Nothing readable at all is a failure, and the card is unchanged.
        let broken = Fixture::default();
        assert_eq!(
            refresh(&card, &broken).unwrap_err(),
            "The podcast's server refused the request"
        );
        assert_eq!(read_card(&card).shows[0].title, "The Garden");
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn card_metadata_cannot_supply_path_components_as_episode_ids() {
        let card = card("unsafe-index");
        let show_dir = card.join(FOLDER).join("Garden");
        fs::create_dir_all(&show_dir).unwrap();
        let show = Show {
            feed: GARDEN.into(),
            title: "Garden".into(),
            episodes: vec![
                Episode {
                    id: "../escape".into(),
                    url: "https://media.example.org/escape.mp3".into(),
                    ..Default::default()
                },
                Episode {
                    id: "0123456789abcdef".into(),
                    url: "https://media.example.org/safe.mp3".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        fs::write(show_dir.join(INDEX_FILE), serde_json::to_vec(&show).unwrap()).unwrap();

        let loaded = read_card(&card);
        assert_eq!(loaded.shows.len(), 1);
        assert_eq!(loaded.shows[0].episodes.len(), 1);
        assert_eq!(loaded.shows[0].episodes[0].id, "0123456789abcdef");
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn download_and_delete_reject_unsafe_episode_and_folder_names() {
        let card = card("unsafe-path");
        let victim = card.join(FOLDER).join("victim.mp3");
        fs::write(&victim, b"keep").unwrap();
        let unsafe_episode = Episode {
            id: "../victim".into(),
            url: "https://media.example.org/victim.mp3".into(),
            ..Default::default()
        };
        assert_eq!(
            download(
                &card,
                "Garden",
                GARDEN,
                &unsafe_episode,
                &Fixture::default(),
                &AtomicBool::new(false),
                |_| {},
            ),
            Err("Invalid podcast episode ID".into())
        );
        delete(&card, "Garden", &unsafe_episode);
        assert_eq!(fs::read(&victim).unwrap(), b"keep");

        let valid_episode = Episode {
            id: "0123456789abcdef".into(),
            url: "https://media.example.org/safe.mp3".into(),
            ..Default::default()
        };
        assert_eq!(
            download(
                &card,
                "../escape",
                GARDEN,
                &valid_episode,
                &Fixture::default(),
                &AtomicBool::new(false),
                |_| {},
            ),
            Err("Invalid podcast show folder".into())
        );
        delete(&card, "../escape", &valid_episode);
        assert_eq!(fs::read(&victim).unwrap(), b"keep");
        fs::remove_dir_all(card).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn podcast_show_symlinks_are_not_used_for_download_or_delete() {
        use std::os::unix::fs::symlink;
        let card = card("symlink-show");
        let outside = card.join("outside");
        fs::create_dir_all(&outside).unwrap();
        let episode = Episode {
            id: "0123456789abcdef".into(),
            url: "https://media.example.org/safe.mp3".into(),
            ..Default::default()
        };
        let victim = outside.join(episode.file_name());
        fs::write(&victim, b"keep").unwrap();
        symlink(&outside, card.join(FOLDER).join("Garden")).unwrap();

        assert!(download(
            &card,
            "Garden",
            GARDEN,
            &episode,
            &Fixture::default(),
            &AtomicBool::new(false),
            |_| {},
        )
        .is_err());
        delete(&card, "Garden", &episode);
        assert_eq!(fs::read(&victim).unwrap(), b"keep");
        fs::remove_dir_all(card).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_episode_audio_is_not_marked_as_downloaded() {
        use std::os::unix::fs::symlink;
        let card = card("symlink-audio");
        let show_dir = card.join(FOLDER).join("Garden");
        fs::create_dir_all(&show_dir).unwrap();
        let episode = Episode {
            id: "0123456789abcdef".into(),
            url: "https://media.example.org/safe.mp3".into(),
            ..Default::default()
        };
        let show = Show {
            feed: GARDEN.into(),
            title: "Garden".into(),
            episodes: vec![episode.clone()],
            ..Default::default()
        };
        fs::write(show_dir.join(INDEX_FILE), serde_json::to_vec(&show).unwrap()).unwrap();
        let outside = card.join("outside.mp3");
        fs::write(&outside, b"not on card").unwrap();
        symlink(&outside, show_dir.join(episode.file_name())).unwrap();

        let loaded = read_card(&card);
        assert!(!loaded.on_card.contains(&episode.id));
        fs::remove_dir_all(card).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn podcast_metadata_symlinks_are_not_read_from_the_card() {
        use std::os::unix::fs::symlink;
        let card = card("symlink-metadata");
        let outside = card.join("outside.json");
        let show_dir = card.join(FOLDER).join("Garden");
        fs::create_dir_all(&show_dir).unwrap();
        fs::write(
            &outside,
            serde_json::to_vec(&Show {
                feed: GARDEN.into(),
                title: "Outside".into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .unwrap();
        symlink(&outside, show_dir.join(INDEX_FILE)).unwrap();
        assert!(read_card(&card).shows.is_empty());

        let feeds_outside = card.join("outside-feeds.txt");
        fs::write(&feeds_outside, GARDEN).unwrap();
        symlink(&feeds_outside, card.join(FOLDER).join(FEEDS_FILE)).unwrap();
        assert!(feeds(&card).is_empty());
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn downloads_go_through_a_part_file_and_empty_ones_are_refused() {
        let card = card("download");
        let episode = Episode {
            id: "0123456789abcdef".into(),
            url: "https://media.example.org/g1.mp3".into(),
            ..Default::default()
        };
        let mut fetch = Fixture::default();
        fetch
            .audio
            .insert(episode.url.clone(), vec![7; MIN_AUDIO_BYTES as usize]);
        let mut part = None;
        download(&card, "Garden", GARDEN, &episode, &fetch, &AtomicBool::new(false), |p| {
            part = Some(p.to_owned())
        })
        .unwrap();
        let dir = card.join(FOLDER).join("Garden");
        assert_eq!(part.unwrap(), dir.join("0123456789abcdef.mp3.part"));
        assert!(dir.join("0123456789abcdef.mp3").is_file());
        assert!(!dir.join("0123456789abcdef.mp3.part").exists());
        // Already there: nothing is fetched again.
        fetch.asked.borrow_mut().clear();
        download(&card, "Garden", GARDEN, &episode, &fetch, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(fetch.asked.borrow().is_empty());
        delete(&card, "Garden", &episode);
        assert!(!dir.join("0123456789abcdef.mp3").exists());
        // An error page instead of audio, and a failed transfer, leave nothing.
        fetch.audio.insert(episode.url.clone(), b"<html>".to_vec());
        assert_eq!(
            download(&card, "Garden", GARDEN, &episode, &fetch, &AtomicBool::new(false), |_| {}).unwrap_err(),
            "The download was empty"
        );
        fetch.audio.clear();
        assert!(download(&card, "Garden", GARDEN, &episode, &fetch, &AtomicBool::new(false), |_| {}).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn cancelled_download_removes_partial_file_and_never_publishes_audio() {
        let card = card("cancel-download");
        let episode = Episode {
            id: "0123456789abcdef".into(),
            url: "https://media.example.org/g1.mp3".into(),
            ..Default::default()
        };
        let cancelled = AtomicBool::new(true);
        let mut started = false;
        let result = download(
            &card,
            "Garden",
            GARDEN,
            &episode,
            &Fixture::default(),
            &cancelled,
            |_| started = true,
        );
        assert_eq!(result, Err("Download cancelled".into()));
        assert!(started);
        let dir = card.join(FOLDER).join("Garden");
        assert!(!dir.join("0123456789abcdef.mp3.part").exists());
        assert!(!dir.join("0123456789abcdef.mp3").exists());
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn https_comes_first_and_plain_http_only_for_feeds_listed_as_http() {
        let card = card("https");
        let plain = "http://feeds.example.org/garden.xml";
        fs::write(card.join(FOLDER).join(FEEDS_FILE), format!("{plain}\n")).unwrap();
        let mut fetch = Fixture::default();
        fetch.feeds.insert(
            GARDEN.into(),
            rss("Garden", &[("g1", "01 Oct 2025 00:00:00 GMT")]),
        );
        // Served over HTTPS too: plain HTTP is never asked for, and the show
        // keeps the address as listed.
        let (now, _) = refresh(&card, &fetch).unwrap();
        assert_eq!(*fetch.asked.borrow(), [GARDEN]);
        assert_eq!(now.shows[0].feed, plain);
        // Only over HTTP: asked for after HTTPS.
        fetch.feeds.clear();
        fetch.feeds.insert(
            plain.into(),
            rss("Garden", &[("g1", "01 Oct 2025 00:00:00 GMT")]),
        );
        fetch.asked.borrow_mut().clear();
        refresh(&card, &fetch).unwrap();
        assert_eq!(*fetch.asked.borrow(), [GARDEN, plain]);
        // An http:// enclosure: plain HTTP only when its feed is http:// too.
        let episode = Episode {
            id: "0123456789abcdef".into(),
            url: "http://media.example.org/g1.mp3".into(),
            ..Default::default()
        };
        fetch
            .audio
            .insert(episode.url.clone(), vec![7; MIN_AUDIO_BYTES as usize]);
        fetch.asked.borrow_mut().clear();
        assert!(download(&card, "Garden", GARDEN, &episode, &fetch, &AtomicBool::new(false), |_| {}).is_err());
        assert_eq!(*fetch.asked.borrow(), ["https://media.example.org/g1.mp3"]);
        download(&card, "Garden", plain, &episode, &fetch, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(card
            .join(FOLDER)
            .join("Garden")
            .join("0123456789abcdef.mp3")
            .is_file());
        fs::remove_dir_all(card).unwrap();
    }

    #[test]
    fn podcast_speed_and_listening_state_persist_atomically() {
        let root = card("speed-state");
        let mut state = podcasts::PodcastState::default();
        assert_eq!(state.speed(), 1.5);
        state.set_speed_percent(175);
        state.listened("episode-1", 120_000, 600_000);
        state.start_episode("episode-1");
        state.enqueue("episode-2", false);
        save_state(&root, &state).unwrap();
        let loaded = load_state(&root);
        assert_eq!(loaded.speed_percent, 175);
        assert_eq!(loaded.speed(), 1.75);
        assert_eq!(loaded.resume_ms("episode-1"), 115_000);
        assert_eq!(loaded.current_episode.as_deref(), Some("episode-1"));
        assert_eq!(loaded.queue, ["episode-2"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_or_broken_state_starts_empty() {
        let root = card("state");
        assert_eq!(load_state(&root), Default::default());
        fs::create_dir_all(root.join("state")).unwrap();
        fs::write(state_path(&root), b"{not json").unwrap();
        assert_eq!(load_state(&root), Default::default());
        fs::remove_dir_all(root).unwrap();
    }
}
