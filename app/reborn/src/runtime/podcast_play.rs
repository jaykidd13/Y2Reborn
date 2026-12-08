//! The runtime side of Podcasts: following the SD card, refreshing feeds
//! and downloading over Wi-Fi through the worker, playing downloaded
//! episodes through the normal player, and keeping where listening stopped.
use crate::{podcasts, Runtime};
use reborn_core::{podcasts::FOLDER, PlaybackState, Screen, Track};
use reborn_observability::Level;
use reborn_ui::WifiStatus;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// While an episode plays, its position is saved this often.
const SAVE_EVERY: Duration = Duration::from_secs(20);

#[derive(Clone, Serialize, Deserialize)]
struct MusicSession {
    queue: Vec<Track>,
    queue_entry_ids: Vec<reborn_core::QueueEntryId>,
    queue_queued: Vec<reborn_core::QueueEntryId>,
    queue_order: Vec<reborn_core::QueueEntryId>,
    queue_source: String,
    queue_origin: Option<reborn_core::QueueOrigin>,
    queue_position: usize,
    position_ms: u64,
    playback: PlaybackState,
    book: Option<reborn_core::books::Listening>,
}

const MAX_MUSIC_SESSION_BYTES: usize = 8 * 1024 * 1024;

fn music_session_path(root: &Path) -> PathBuf {
    root.join("state/podcast-music-session.json")
}

fn save_music_session(root: &Path, session: &MusicSession) -> Result<(), String> {
    let bytes = serde_json::to_vec(session).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_MUSIC_SESSION_BYTES {
        return Err("Saved music queue exceeds the 8 MiB recovery limit".into());
    }
    fs::create_dir_all(root.join("state")).map_err(|e| e.to_string())?;
    reborn_core::atomic_write(&music_session_path(root), &bytes).map_err(|e| e.to_string())
}

fn load_music_session(root: &Path) -> Result<Option<MusicSession>, String> {
    let file = match fs::File::open(music_session_path(root)) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_MUSIC_SESSION_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_MUSIC_SESSION_BYTES {
        return Err("Saved music queue exceeds the 8 MiB recovery limit".into());
    }
    serde_json::from_slice(&bytes).map(Some).map_err(|e| e.to_string())
}

fn clear_music_session(root: &Path) {
    let _ = fs::remove_file(music_session_path(root));
}

pub(crate) struct Podcasts {
    worker: Option<podcasts::Worker>,
    /// The music session is held aside while a podcast episode plays; podcast
    /// playback must never consume or overwrite the listener's music queue.
    music: Option<MusicSession>,
    /// The listening state was read from the data folder.
    loaded: bool,
    /// The card whose shows are shown.
    card: Option<PathBuf>,
    /// The episode downloading and, once it began, its partial file.
    download: Option<(String, Option<PathBuf>)>,
    /// Downloads that failed in this session; tried again after a refresh.
    failed: HashSet<String>,
    saved: Instant,
    /// The episode last seen playing and its position.
    playing: Option<(String, u64)>,
}

impl Podcasts {
    pub(crate) fn new(headless: bool) -> Result<Self, String> {
        Ok(Self {
            worker: if headless {
                None
            } else {
                Some(podcasts::Worker::spawn().map_err(|e| e.to_string())?)
            },
            music: None,
            loaded: false,
            card: None,
            download: None,
            failed: HashSet::new(),
            saved: Instant::now(),
            playing: None,
        })
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// A track id for an episode, apart from the library's (positive) ids.
fn episode_track_id(id: &str) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    -((h >> 2) as i64) - 1
}

/// Podcast audio on removable storage must be a regular file, not a symlink
/// that redirects playback outside the SD-card show directory.
fn regular_episode_size(path: &Path) -> Result<u64, String> {
    let show_dir = path
        .parent()
        .ok_or_else(|| "That podcast episode has an invalid path".to_string())?;
    let podcasts_dir = show_dir
        .parent()
        .ok_or_else(|| "That podcast episode has an invalid path".to_string())?;
    let card_dir = podcasts_dir
        .parent()
        .ok_or_else(|| "That podcast episode has an invalid path".to_string())?;
    for directory in [card_dir, podcasts_dir, show_dir] {
        if !fs::symlink_metadata(directory).is_ok_and(|metadata| metadata.file_type().is_dir()) {
            return Err("That podcast folder is not a regular directory".into());
        }
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| "That episode is missing from the card")?;
    if !metadata.file_type().is_file() {
        return Err("That podcast episode is not a regular file".into());
    }
    Ok(metadata.len())
}

impl Runtime {
    /// Current podcast tempo, if the active track is a downloaded episode.
    pub(crate) fn podcast_speed(&self) -> Option<f32> {
        self.current_episode().map(|_| self.ui.podcasts.state.speed())
    }

    /// Change the podcast-only tempo and reload the current episode from its current source position.
    pub(crate) fn set_podcast_speed(&mut self, percent: u16) -> Result<(), String> {
        self.ui.podcasts.state.set_speed_percent(percent);
        self.ui.podcasts.dirty = true;
        if self.current_episode().is_some()
            && matches!(self.model.playback, PlaybackState::Playing | PlaybackState::Buffering)
        {
            self.load()?;
        }
        Ok(())
    }

    /// Refreshing or downloading keeps Wi-Fi up and the player awake.
    pub(crate) fn podcast_busy(&self) -> bool {
        self.ui.podcasts.refreshing || self.podcasts.download.is_some()
    }

    fn podcast_online(&self) -> bool {
        matches!(self.ui.wifi.status, WifiStatus::Connected(_))
    }

    /// The SD card, when one is in.
    fn podcast_card(&self) -> Option<PathBuf> {
        self.model
            .sources
            .iter()
            .find(|s| s.online && matches!(s.kind, reborn_core::MediaSource::SdCard(_)))
            .map(|s| s.root.clone())
    }

    pub(crate) fn podcast_refresh(&mut self) {
        let Some(card) = self.podcast_card() else {
            self.ui.flash("Insert the SD card with your podcasts");
            return;
        };
        let v = &mut self.ui.podcasts;
        if v.refreshing {
            return;
        }
        if let Some(worker) = &self.podcasts.worker {
            if worker.refresh(card) {
                v.refreshing = true;
                v.problem = None;
            }
        }
    }

    /// Export the current subscriptions to a portable OPML file on the SD card.
    pub(crate) fn podcast_export(&mut self) {
        let Some(card) = self.podcast_card() else {
            self.ui.flash("Insert the SD card with your podcasts");
            return;
        };
        match crate::podcast_export::export_opml(&card) {
            Ok(_) => self.ui.flash("Subscriptions exported to Podcasts/Subscriptions.opml"),
            Err(error) => {
                self.log.emit(
                    Level::Warn,
                    "podcasts",
                    "opml_export_failed",
                    &error,
                    None,
                    json!({}),
                );
                self.ui.flash("Couldn't export subscriptions; check the SD card");
            }
        }
    }

    /// Starts the next waiting download, when on Wi-Fi and none runs.
    pub(crate) fn podcast_next_download(&mut self) {
        if self.podcasts.download.is_some() || !self.podcast_online() {
            return;
        }
        let Some(card) = self.podcasts.card.clone() else {
            return;
        };
        let v = &self.ui.podcasts;
        let failed = &self.podcasts.failed;
        let Some((show, episode)) = v
            .state
            .next_download(&v.shows, |id| v.is_on_card(id) || failed.contains(id))
        else {
            return;
        };
        let id = episode.id.clone();
        if self
            .podcasts
            .worker
            .as_ref()
            .is_some_and(|w| w.download(card, show, episode.clone()))
        {
            self.ui.podcasts.downloading = Some((id.clone(), 0));
            self.podcasts.download = Some((id, None));
        }
    }

    /// Plays a downloaded episode from where listening left off.
    pub(crate) fn play_episode(&mut self, id: &str) -> Result<(), String> {
        let card = self.podcasts.card.clone().ok_or("Insert the SD card")?;
        let source = self
            .model
            .sources
            .iter()
            .find(|s| s.online && s.root == card)
            .map(|s| s.id.clone())
            .ok_or("Insert the SD card")?;
        let v = &self.ui.podcasts;
        let (show, e) = v.find(id).ok_or("That episode is no longer on the card")?;
        let file = e.file_name();
        let path = card.join(FOLDER).join(&show.folder).join(&file);
        let size = regular_episode_size(&path)?;
        let track = Track {
            id: episode_track_id(id),
            source_id: source,
            filename: file,
            path,
            size,
            title: e.title.clone(),
            artist: show.title.clone(),
            album: show.title.clone(),
            album_artist: show.title.clone(),
            duration_ms: e.duration_ms(),
            online: true,
            ..Default::default()
        };
        let position = v.state.resume_ms(id);
        if self.podcasts.music.is_none() {
            let saved = MusicSession {
                queue: self.model.queue.clone(),
                queue_entry_ids: self.model.queue_entry_ids.clone(),
                queue_queued: self.model.queue_queued.clone(),
                queue_order: self.model.queue_order.clone(),
                queue_source: self.model.queue_source.clone(),
                queue_origin: self.model.queue_origin.clone(),
                queue_position: self.model.queue_position,
                position_ms: self.model.position_ms,
                playback: self.model.playback,
                book: self.model.book.clone(),
            };
            // Persist before replacing the live music queue so a process crash
            // cannot strand the listener with only the temporary podcast track.
            save_music_session(&self.root, &saved)?;
            self.podcasts.music = Some(saved);
        }
        self.ui.podcasts.state.start_episode(id);
        // Commit the recovery marker before replacing the current music track.
        if let Err(error) = podcasts::save_state(&self.root, &self.ui.podcasts.state) {
            self.ui.podcasts.state.current_episode = None;
            return Err(error);
        }
        self.ui.podcasts.dirty = false;
        self.podcasts.saved = Instant::now();
        self.model.book = None;
        if let Err(error) = self.model.replace_queue(vec![track], 0) {
            self.ui.podcasts.state.current_episode = None;
            self.ui.podcasts.dirty = true;
            let _ = podcasts::save_state(&self.root, &self.ui.podcasts.state);
            self.podcasts.music = None;
            clear_music_session(&self.root);
            return Err(error.to_string());
        }
        self.model.position_ms = position;
        self.podcasts.playing = Some((id.to_owned(), position));
        self.load()
    }

    /// Restore the untouched music queue after the podcast queue ends.
    fn restore_music(&mut self) -> Result<(), String> {
        let saved = match self.podcasts.music.take() {
            Some(saved) => Some(saved),
            None => load_music_session(&self.root)?,
        };
        let Some(saved) = saved else {
            self.model.queue.clear();
            self.model.queue_entry_ids.clear();
            self.model.queue_queued.clear();
            self.model.queue_order.clear();
            self.model.queue_source.clear();
            self.model.queue_origin = None;
            self.model.book = None;
            self.model.queue_position = 0;
            self.model.position_ms = 0;
            self.model.playback = PlaybackState::Stopped;
            self.model.invalidate();
            self.podcasts.playing = None;
            self.ui.podcasts.state.current_episode = None;
            self.ui.podcasts.dirty = true;
            self.dirty.mark_both();
            self.checkpoint();
            clear_music_session(&self.root);
            return Ok(());
        };
        self.model.queue = saved.queue;
        self.model.queue_entry_ids = saved.queue_entry_ids;
        self.model.queue_queued = saved.queue_queued;
        self.model.queue_order = saved.queue_order;
        self.model.queue_source = saved.queue_source;
        self.model.queue_origin = saved.queue_origin;
        self.model.queue_position = saved.queue_position.min(self.model.queue.len().saturating_sub(1));
        self.model.position_ms = saved.position_ms;
        self.model.book = saved.book;
        let was_playing = matches!(saved.playback, PlaybackState::Playing | PlaybackState::Buffering);
        let was_stopped = saved.playback == PlaybackState::Stopped;
        self.model.invalidate();
        self.podcasts.playing = None;
        self.ui.podcasts.state.current_episode = None;
        self.ui.podcasts.dirty = true;
        self.dirty.mark_both();
        self.checkpoint();
        let restored = if self.model.current().is_some() && !was_stopped {
            self.load().map(|()| {
                if !was_playing {
                    self.playback.hold(true);
                    self.model.playback = PlaybackState::Paused;
                }
            })
        } else {
            self.model.playback = PlaybackState::Stopped;
            Ok(())
        };
        if restored.is_ok() {
            clear_music_session(&self.root);
        }
        restored
    }

    /// Deletes an episode's audio (stopping it if it plays), or cancels its
    /// download.
    pub(crate) fn delete_episode(&mut self, id: &str) {
        if self.current_episode().as_deref() == Some(id) {
            self.model.invalidate();
            self.playback.stop(self.model.generation);
            let _ = self.restore_music();
        }
        // Stop the active curl child (or mark a queued job cancelled) before
        // removing its partial file and forgetting the episode.
        let cancelling_download = self.podcasts.download.as_ref().is_some_and(|(active, _)| active == id);
        if cancelling_download {
            if let Some(worker) = &self.podcasts.worker {
                worker.cancel_download(id);
            }
        }
        let (card, v) = (self.podcasts.card.clone(), &mut self.ui.podcasts);
        if let (Some(card), Some((show, e))) = (card, v.find(id)) {
            podcasts::delete(&card, &show.folder, e);
        }
        v.on_card.remove(id);
        v.state.forget(id);
        v.dirty = true;
        self.log
            .emit(Level::Info, "podcasts", "deleted", id, None, json!({}));
    }

    /// The episode the current track is, by its file in a show's folder.
    fn current_episode(&self) -> Option<String> {
        let track = self.model.current()?;
        let show = track.path.parent()?;
        if show.parent()?.file_name()? != FOLDER {
            return None;
        }
        let id = track.path.file_stem()?.to_str()?;
        self.ui.podcasts.find(id).map(|_| id.to_owned())
    }

    /// Queue edits are applied to the original music queue, not the temporary podcast track.
    pub(crate) fn restore_music_for_queue_action(&mut self) -> Result<(), String> {
        if self.current_episode().is_some() {
            self.restore_music()?;
        }
        Ok(())
    }

    /// A normal music/book selection supersedes the temporary podcast session.
    pub(crate) fn abandon_podcast_session_for_music(&mut self) {
        if self.current_episode().is_some() {
            self.podcasts.music = None;
            clear_music_session(&self.root);
            self.podcasts.playing = None;
            self.ui.podcasts.state.current_episode = None;
            self.ui.podcasts.dirty = true;
        }
    }

    /// Previous on a podcast restarts the current episode from the beginning.
    pub(crate) fn previous_podcast_episode(&mut self) -> Result<bool, String> {
        if self.current_episode().is_none() { return Ok(false); }
        self.model.position_ms = 0;
        self.load()?;
        Ok(true)
    }

    /// Skip to the next podcast episode, or return to the saved music session.
    pub(crate) fn next_podcast_episode(&mut self) -> Result<bool, String> {
        if self.current_episode().is_none() { return Ok(false); }
        if let Some(next) = self.ui.podcasts.state.advance_queue() {
            self.play_episode(&next)?;
        } else {
            self.restore_music()?;
        }
        Ok(true)
    }

    /// The current episode played to its end.
    pub(crate) fn episode_ended(&mut self) -> bool {
        let Some(id) = self.current_episode() else { return false; };
        {
            let v = &mut self.ui.podcasts;
            v.dirty |= v.state.mark_played(&id);
        }
        if let Some(next) = self.ui.podcasts.state.advance_queue() {
            if let Err(error) = self.play_episode(&next) {
                self.ui.podcasts.problem = Some(error.clone());
                self.log.emit(Level::Warn, "podcasts", "queue_advance_failed", &error, None, json!({}));
                let _ = self.restore_music();
            }
        } else if let Err(error) = self.restore_music() {
            self.ui.podcasts.problem = Some(error.clone());
            self.log.emit(Level::Warn, "podcasts", "music_restore_failed", &error, None, json!({}));
        }
        true
    }

    /// Keeps the playing episode's position, and saves listening now and
    /// then while playing, at once otherwise.
    fn follow_episode(&mut self) {
        let current = self.current_episode();
        let position = self.model.position_ms;
        let v = &mut self.ui.podcasts;
        if v.playing != current {
            v.playing.clone_from(&current);
            self.dirty.mark_render();
        }
        if let Some(id) = current {
            let moved = self
                .podcasts
                .playing
                .as_ref()
                .is_none_or(|(was, at)| *was != id || *at != position);
            if moved {
                let duration = self.model.current().map_or(0, |t| t.duration_ms);
                v.dirty |= v.state.listened(&id, position, duration);
                self.podcasts.playing = Some((id, position));
            }
        }
        let playing = matches!(
            self.model.playback,
            PlaybackState::Playing | PlaybackState::Buffering
        );
        let save_interval = if playing { SAVE_EVERY } else { Duration::from_secs(1) };
        if v.dirty && self.podcasts.saved.elapsed() >= save_interval {
            match podcasts::save_state(&self.root, &v.state) {
                Ok(()) => v.dirty = false,
                Err(error) => {
                    self.log.emit(Level::Warn, "podcasts", "save_failed", &error, None, json!({}));
                    // Keep the dirty flag; retry after a bounded delay rather than losing progress.
                }
            }
            self.podcasts.saved = Instant::now();
        }
    }

    /// Once per main-loop pass: follows the card, applies the worker's
    /// replies and download progress, keeps listening, and starts the next
    /// download when on Wi-Fi.
    pub(crate) fn pump_podcasts(&mut self) {
        if !self.podcasts.loaded {
            self.podcasts.loaded = true;
            self.ui.podcasts.state = podcasts::load_state(&self.root);
            // A process restart ends the active episode. Restore the original
            // music/audiobook session if the durable snapshot exists.
            if self.ui.podcasts.state.current_episode.take().is_some() {
                self.ui.podcasts.dirty = true;
                match load_music_session(&self.root) {
                    Ok(Some(saved)) => {
                        self.podcasts.music = Some(saved);
                        if let Err(error) = self.restore_music() {
                            self.ui.podcasts.problem = Some(format!("Couldn't restore the previous music queue: {error}"));
                            self.log.emit(Level::Warn, "podcasts", "music_recovery_failed", &error, None, json!({}));
                            self.podcasts.music = load_music_session(&self.root).ok().flatten();
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        self.ui.podcasts.problem = Some(format!("Saved music queue couldn't be read: {error}"));
                        self.log.emit(Level::Warn, "podcasts", "music_snapshot_invalid", &error, None, json!({}));
                    }
                }
            } else {
                // A snapshot without an interrupted-podcast marker is from a
                // crash before the temporary queue was installed.
                clear_music_session(&self.root);
            }
        }
        self.ui.podcasts.now = unix_now();
        let card = self.podcast_card();
        if card != self.podcasts.card {
            let v = &mut self.ui.podcasts;
            v.card = card.is_some();
            v.shows.clear();
            v.on_card.clear();
            if let (Some(card), Some(worker)) = (&card, &self.podcasts.worker) {
                worker.read(card.clone());
            }
            self.podcasts.card = card;
            self.dirty.mark_render();
        }
        let replies: Vec<podcasts::Reply> = self
            .podcasts
            .worker
            .as_ref()
            .map(|w| w.replies.try_iter().collect())
            .unwrap_or_default();
        for reply in replies {
            self.podcast_reply(reply);
            self.dirty.mark_render();
        }
        if let Some((id, Some(part))) = &self.podcasts.download {
            let got = fs::metadata(part).map_or(0, |m| m.len());
            let shown = self.ui.podcasts.downloading.as_ref().map_or(0, |d| d.1);
            if got / 1_000_000 != shown / 1_000_000 {
                self.ui.podcasts.downloading = Some((id.clone(), got));
                let visible = matches!(
                    self.model.screen,
                    Screen::Podcasts | Screen::PodcastSubscriptions | Screen::PodcastRecent | Screen::PodcastDownloads | Screen::PodcastHistory | Screen::PodcastQueue | Screen::PodcastShow | Screen::PodcastEpisode
                );
                if visible && !self.model.screen_off {
                    self.dirty.mark_render();
                }
            }
        }
        self.follow_episode();
        self.podcast_next_download();
    }

    fn podcast_reply(&mut self, reply: podcasts::Reply) {
        let current = self.podcasts.card.clone();
        let v = &mut self.ui.podcasts;
        match reply {
            podcasts::Reply::Read(card, read) => {
                if Some(&card) == current.as_ref() {
                    v.shows = read.shows;
                    v.on_card = read.on_card;
                    let on_card = &v.on_card;
                    v.state.wanted.retain(|id| !on_card.contains(id));
                }
            }
            podcasts::Reply::Refreshed(card, result) => {
                v.refreshing = false;
                match result {
                    Ok((read, failed)) if Some(&card) == current.as_ref() => {
                        let known: HashSet<&str> = v
                            .shows
                            .iter()
                            .flat_map(|s| s.episodes.iter().map(|e| e.id.as_str()))
                            .collect();
                        let new = read
                            .shows
                            .iter()
                            .flat_map(|s| &s.episodes)
                            .filter(|e| !known.contains(e.id.as_str()))
                            .count();
                        v.shows = read.shows;
                        v.on_card = read.on_card;
                        let on_card = &v.on_card;
                        v.state
                            .refreshed(&v.shows, |id| on_card.contains(id), unix_now());
                        v.dirty = true;
                        v.problem = match failed.len() {
                            0 => None,
                            1 => Some("1 feed couldn't be read".into()),
                            n => Some(format!("{n} feeds couldn't be read")),
                        };
                        self.ui.flash(match new {
                            0 => "No new episodes".to_owned(),
                            1 => "1 new episode".to_owned(),
                            n => format!("{n} new episodes"),
                        });
                        self.podcasts.failed.clear();
                    }
                    Ok(_) => {}
                    Err(e) => {
                        self.log.emit(
                            Level::Warn,
                            "podcasts",
                            "refresh_failed",
                            &e,
                            None,
                            json!({}),
                        );
                        v.problem = Some(e);
                    }
                }
            }
            podcasts::Reply::Started { id, part } => {
                self.podcasts.download = Some((id, Some(part)));
            }
            podcasts::Reply::Downloaded { id, result } => {
                self.podcasts.download = None;
                v.downloading = None;
                match result {
                    Ok(()) if v.state.wanted.contains(&id) => {
                        v.state.wanted.retain(|w| *w != id);
                        v.on_card.insert(id.clone());
                        v.dirty = true;
                        self.log
                            .emit(Level::Info, "podcasts", "downloaded", &id, None, json!({}));
                    }
                    // Deleted (cancelled) while it downloaded.
                    Ok(()) => {
                        if let (Some(card), Some((show, e))) = (current, v.find(&id)) {
                            podcasts::delete(&card, &show.folder, e);
                        }
                    }
                    Err(error) if error == "Download cancelled" => {
                        self.podcasts.failed.remove(&id);
                    }
                    Err(error) => {
                        self.log.emit(
                            Level::Warn,
                            "podcasts",
                            "download_failed",
                            &error,
                            None,
                            json!({"id":id}),
                        );
                        v.problem = Some(error);
                        self.podcasts.failed.insert(id);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod music_session_tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("reborn-music-session-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn music_session_survives_atomic_save_and_reload() {
        let root = root("roundtrip");
        let session = MusicSession {
            queue: vec![Track {
                id: 42,
                path: PathBuf::from("/media/sd/Music/song.mp3"),
                title: "Saved song".into(),
                online: true,
                ..Default::default()
            }],
            queue_entry_ids: vec![reborn_core::QueueEntryId(7)],
            queue_queued: vec![],
            queue_order: vec![reborn_core::QueueEntryId(7)],
            queue_source: "Songs".into(),
            queue_origin: None,
            queue_position: 0,
            position_ms: 123_456,
            playback: PlaybackState::Paused,
            book: None,
        };
        save_music_session(&root, &session).unwrap();
        let restored = load_music_session(&root).unwrap().unwrap();
        assert_eq!(restored.queue[0].id, 42);
        assert_eq!(restored.queue[0].title, "Saved song");
        assert_eq!(restored.queue_entry_ids, [reborn_core::QueueEntryId(7)]);
        assert_eq!(restored.position_ms, 123_456);
        assert_eq!(restored.playback, PlaybackState::Paused);
        clear_music_session(&root);
        assert!(load_music_session(&root).unwrap().is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn podcast_playback_rejects_non_regular_episode_files() {
        let root = root("podcast-regular-file");
        let show = root.join("Podcasts").join("Show");
        fs::create_dir_all(&show).unwrap();
        let regular = show.join("episode.mp3");
        fs::write(&regular, b"audio").unwrap();
        assert_eq!(regular_episode_size(&regular).unwrap(), 5);
        assert!(regular_episode_size(&show.join("missing.mp3")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn podcast_playback_rejects_symlinked_episode_files_and_show_directories() {
        use std::os::unix::fs::symlink;
        let root = root("podcast-symlink");
        let podcasts = root.join("Podcasts");
        let show = podcasts.join("Show");
        fs::create_dir_all(&show).unwrap();
        let outside = root.join("outside.mp3");
        let link = show.join("episode.mp3");
        fs::write(&outside, b"audio outside the show").unwrap();
        symlink(&outside, &link).unwrap();
        assert!(regular_episode_size(&link).is_err());
        fs::remove_file(&link).unwrap();

        let external_show = root.join("external-show");
        fs::create_dir_all(&external_show).unwrap();
        fs::write(external_show.join("episode.mp3"), b"audio outside the card").unwrap();
        let linked_show = podcasts.join("Linked Show");
        symlink(&external_show, &linked_show).unwrap();
        assert!(regular_episode_size(&linked_show.join("episode.mp3")).is_err());
        assert_eq!(fs::read(&outside).unwrap(), b"audio outside the show");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn oversized_music_session_is_rejected_before_deserialization() {
        let root = root("oversized");
        fs::create_dir_all(root.join("state")).unwrap();
        fs::write(music_session_path(&root), vec![b'x'; MAX_MUSIC_SESSION_BYTES + 1]).unwrap();
        assert!(load_music_session(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
