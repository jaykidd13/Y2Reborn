//! Home > Podcasts: the shows whose feeds are listed on the SD card, each
//! show's episodes, and one episode's page (what it is, Play or Download,
//! Mark played, Delete, and its description).
//!
//! The episode page is a document of blocks (`Block`); the wheel moves
//! through the focusable ones (the actions and the pieces of the
//! description), which are also the screen's rows. Drawing is in
//! `views_podcasts`.
use crate::{
    pages::{Hero, Page},
    Item, RowKind, Ui, WifiStatus,
};
use reborn_core::{
    podcast_text,
    podcasts::{age_text, length_text, Episode, PodcastState, Show},
    AppModel, ConfirmAction, Effect, Modal, Screen,
};
use std::collections::HashSet;

#[derive(Debug, Clone, Default)]
pub struct PodcastsView {
    /// The shows on the SD card, in the order of the feed list.
    pub shows: Vec<Show>,
    pub state: PodcastState,
    /// Episodes whose audio is on the card.
    pub on_card: HashSet<String>,
    /// The episode downloading now and the bytes it has so far.
    pub downloading: Option<(String, u64)>,
    pub refreshing: bool,
    /// The last refresh's or download's problem, in plain words.
    pub problem: Option<String>,
    /// An SD card is in.
    pub card: bool,
    /// The episode playing now (set by the app).
    pub playing: Option<String>,
    /// Unix seconds, for "3 days ago" (set by the app; fixed in previews).
    pub now: i64,
    /// `state` changed and should be saved.
    pub dirty: bool,
}

impl PodcastsView {
    pub fn show(&self, folder: &str) -> Option<&Show> {
        self.shows.iter().find(|s| s.folder == folder)
    }

    /// An episode and its show, by episode id.
    pub fn find(&self, id: &str) -> Option<(&Show, &Episode)> {
        self.shows
            .iter()
            .find_map(|s| s.episode(id).map(|e| (s, e)))
    }

    pub fn is_on_card(&self, id: &str) -> bool {
        self.on_card.contains(id)
    }

    /// How far the download of `id` is: Some(None) while it runs with an
    /// unknown size.
    pub fn download_progress(&self, id: &str) -> Option<Option<f32>> {
        let (dl, got) = self.downloading.as_ref().filter(|(dl, _)| dl == id)?;
        let size = self.find(dl).map_or(0, |(_, e)| e.length);
        Some((size > 0).then(|| (*got as f32 / size as f32).clamp(0., 0.99)))
    }

    /// An episode's second line: its download, or how much is left, or when
    /// it came out and how long it is.
    pub fn episode_detail(&self, e: &Episode) -> String {
        match self.download_progress(&e.id) {
            Some(Some(part)) => return format!("Downloading {}%", (part * 100.) as u32),
            Some(None) => return "Downloading…".into(),
            None => {}
        }
        if !self.is_on_card(&e.id) && self.state.wanted.contains(&e.id) {
            return "Waiting to download".into();
        }
        let l = self.state.listening(&e.id);
        if l.played {
            return "Played".into();
        }
        let total = e.duration_ms();
        if l.position_ms > 0 && total > l.position_ms {
            let left = (total - l.position_ms).div_ceil(1000);
            return format!("{} left", length_text(left));
        }
        joined(&[&age_text(e.published, self.now), &length_text(e.duration_s)])
    }

    /// How much of `id` has been heard, 0..=1.
    pub fn heard(&self, e: &Episode) -> f32 {
        let l = self.state.listening(&e.id);
        if l.played {
            return 1.;
        }
        let total = e.duration_ms();
        if total == 0 {
            return 0.;
        }
        (l.position_ms as f32 / total as f32).clamp(0., 1.)
    }

    fn checked_text(&self, online: bool) -> String {
        if self.refreshing {
            return "Checking…".into();
        }
        if let Some(problem) = &self.problem {
            return problem.clone();
        }
        if !online {
            return "Needs Wi-Fi".into();
        }
        match self.state.checked {
            Some(t) => format!("Checked {}", ago(self.now - t)),
            None => String::new(),
        }
    }
}

fn ago(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 90 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 2 * 86400 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86400),
    }
}

/// "Today · 42 min", leaving out what is empty.
fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn online(ui: &Ui) -> bool {
    matches!(ui.wifi.status, WifiStatus::Connected(_))
}

/// The page of a podcast screen.
pub(crate) fn page(ui: &Ui, m: &AppModel) -> Page {
    let v = &ui.podcasts;
    match m.screen {
        Screen::PodcastShow => show_page(v, &m.navigation.filter),
        Screen::PodcastEpisode => Page {
            rows: page_rows(&episode_page(v, &m.navigation.filter)),
            ..Default::default()
        },
        Screen::PodcastSubscriptions => subscriptions_page(ui),
        Screen::PodcastRecent => episode_list(v, |id| true, |a, b| b.published.cmp(&a.published)),
        Screen::PodcastDownloads => episode_list(v, |id| v.is_on_card(id) || v.state.wanted.contains(&id.to_owned()), |a, b| b.published.cmp(&a.published)),
        Screen::PodcastHistory => episode_list(v, |id| v.state.listening(id).played || v.state.listening(id).position_ms > 0, |a, b| b.published.cmp(&a.published)),
        Screen::PodcastQueue => queue_page(v),
        _ => home_page(ui),
    }
}

/// Home > Podcasts: Check for New Episodes, then the shows.
fn subscriptions_page(ui: &Ui) -> Page {
    let v = &ui.podcasts;
    if !v.card {
        return Page {
            hero: Some(Hero {
                title: "No SD card".into(),
                body: "Podcasts are kept on the SD card. Insert it to see your shows.".into(),
            }),
            ..Default::default()
        };
    }
    let mut rows = vec![
        Item::new("Check for New Episodes", "pod_refresh")
            .with_secondary(v.checked_text(online(ui))),
        Item::new("Export Subscriptions", "pod_export"),
    ];
    for show in &v.shows {
        let here = show.episodes.iter().filter(|e| v.is_on_card(&e.id)).count();
        let detail = match here {
            0 => match show.episodes.len() {
                1 => "1 episode".to_owned(),
                n => format!("{n} episodes"),
            },
            n => format!("{n} on the player"),
        };
        rows.push(
            Item::new(&show.title, format!("pod_show:{}", show.folder))
                .with_secondary(detail)
                .with_kind(RowKind::Chevron),
        );
    }
    let hero = v.shows.is_empty().then(|| Hero {
        title: "No podcasts yet".into(),
        body: "Put feed addresses in Podcasts/feeds.txt on the SD card, one per line, then \
               check for new episodes on Wi-Fi."
            .into(),
    });
    Page {
        hero,
        rows,
        ..Default::default()
    }
}

/// Podcast landing page: recent, subscriptions, downloads, history and the independent queue.
fn home_page(ui: &Ui) -> Page {
    let v = &ui.podcasts;
    if !v.card {
        return Page { hero: Some(Hero { title: "No SD card".into(), body: "Podcasts are kept on the SD card. Insert it to see your shows.".into() }), ..Default::default() };
    }
    Page { rows: vec![
        Item::new("Recent Episodes", "pod_recent").with_kind(RowKind::Chevron),
        Item::new("Subscriptions", "pod_subscriptions").with_secondary(format!("{} shows", v.shows.len())).with_kind(RowKind::Chevron),
        Item::new("Downloads", "pod_downloads").with_secondary(format!("{} on the player", v.on_card.len())).with_kind(RowKind::Chevron),
        Item::new("History", "pod_history").with_kind(RowKind::Chevron),
        Item::new("Up Next", "pod_queue").with_secondary(format!("{} queued", v.state.queue.len())).with_kind(RowKind::Chevron),
        Item::new("Check for New Episodes", "pod_refresh").with_secondary(v.checked_text(online(ui))),
        Item::new("Export Subscriptions", "pod_export"),
    ], ..Default::default() }
}

fn episode_list<F, C>(v: &PodcastsView, include: F, compare: C) -> Page
where F: Fn(&str) -> bool, C: Fn(&Episode, &Episode) -> std::cmp::Ordering {
    let mut episodes: Vec<(&Show, &Episode)> = v.shows.iter().flat_map(|show| show.episodes.iter().map(move |e| (show, e))).filter(|(_, e)| include(&e.id)).collect();
    episodes.sort_by(|(_, a), (_, b)| compare(a, b));
    let rows = episodes.into_iter().map(|(show, e)| Item::new(&e.title, format!("pod_ep:{}", e.id)).with_secondary(format!("{} · {}", show.title, v.episode_detail(e)))).collect();
    Page { rows, hero: None, ..Default::default() }
}

fn queue_page(v: &PodcastsView) -> Page {
    let rows = v.state.queue.iter().filter_map(|id| v.find(id).map(|(_, e)| Item::new(&e.title, format!("pod_ep:{id}")).with_secondary("Up Next · Select to view"))).collect();
    Page { rows, hero: (v.state.queue.is_empty()).then(|| Hero { title: "Queue is empty".into(), body: "Open an episode and choose Play Next or Add to Queue.".into() }), ..Default::default() }
}

/// A show's episodes, newest first.
fn show_page(v: &PodcastsView, folder: &str) -> Page {
    let Some(show) = v.show(folder) else {
        return Page {
            hero: Some(Hero {
                title: "This show is no longer here".into(),
                body: String::new(),
            }),
            ..Default::default()
        };
    };
    let rows: Vec<Item> = show
        .episodes
        .iter()
        .map(|e| {
            Item::new(&e.title, format!("pod_ep:{}", e.id)).with_secondary(v.episode_detail(e))
        })
        .collect();
    let hero = rows.is_empty().then(|| Hero {
        title: "No episodes".into(),
        body: "The feed lists no audio episodes.".into(),
    });
    Page {
        hero,
        rows,
        ..Default::default()
    }
}

/// One part of an episode's page, top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Block {
    /// Title, when, length and progress.
    Header,
    /// A line of buttons, each a row.
    Actions(Vec<Item>),
    Heading(String),
    /// A piece of the description (a row); `first` starts a paragraph.
    Text {
        item: Item,
        first: bool,
    },
    /// A quiet line, e.g. when there is no description.
    Note(String),
}

impl Block {
    pub(crate) fn rows(&self) -> &[Item] {
        match self {
            Block::Actions(items) => items,
            Block::Text { item, .. } => std::slice::from_ref(item),
            _ => &[],
        }
    }
}

/// The episode page: Play or Resume, Mark played and Delete for an episode
/// on the card; its download while it waits or runs; else Download.
pub(crate) fn episode_page(v: &PodcastsView, id: &str) -> Vec<Block> {
    let Some((_, e)) = v.find(id) else {
        return vec![Block::Note("This episode is no longer here".into())];
    };
    let mut actions = vec![];
    if v.is_on_card(id) {
        let l = v.state.listening(id);
        actions.push(if v.playing.as_deref() == Some(id) {
            Item::new("Now Playing", "now_playing")
        } else if l.position_ms > 0 && !l.played {
            Item::new("Resume", format!("pod_play:{id}"))
        } else {
            Item::new("Play", format!("pod_play:{id}"))
        });
        if !l.played {
            actions.push(Item::new("Mark played", format!("pod_played:{id}")));
        }
        actions.push(Item::new("Delete", format!("pod_delete:{id}")));
        // Queue actions live in their own row to keep the 480px pill layout readable.
    } else if v.state.wanted.iter().any(|w| w == id) {
        let label = match v.download_progress(id) {
            Some(Some(part)) => format!("Downloading {}%", (part * 100.) as u32),
            Some(None) => "Downloading…".into(),
            None => "Waiting to download".into(),
        };
        actions.push(Item::new(label, format!("pod_wait:{id}")));
        actions.push(Item::new("Cancel", format!("pod_delete:{id}")));
    } else {
        actions.push(Item::new("Download", format!("pod_download:{id}")));
    }
    let mut blocks = vec![
        Block::Header,
        Block::Actions(actions),
    ];
    if v.is_on_card(id) {
        let queue_actions = if v.state.queue.iter().any(|queued| queued == id) {
            vec![Item::new("Remove from Up Next", format!("pod_queue_remove:{id}"))]
        } else {
            vec![
                Item::new("Play Next", format!("pod_enqueue_next:{id}")),
                Item::new("Add to Queue", format!("pod_enqueue:{id}")),
            ]
        };
        blocks.push(Block::Actions(queue_actions));
    }
    blocks.push(Block::Actions(vec![
        Item::new("Slower", "pod_speed_down"),
        Item::new(format!("{:.2}×", v.state.speed()), "pod_speed_current"),
        Item::new("Faster", "pod_speed_up"),
    ]));
    blocks.push(Block::Heading("About this episode".into()));
    if e.description.is_empty() {
        blocks.push(Block::Note("No description".into()));
    } else {
        let mut n = 0;
        for paragraph in e.description.split('\n') {
            for (i, piece) in podcast_text::chunks(paragraph).into_iter().enumerate() {
                blocks.push(Block::Text {
                    item: Item::new(piece, format!("pod_text:{n}")),
                    first: i == 0,
                });
                n += 1;
            }
        }
    }
    blocks
}

/// The rows of a page: its focusable blocks in order.
pub(crate) fn page_rows(blocks: &[Block]) -> Vec<Item> {
    blocks
        .iter()
        .flat_map(|b| b.rows().iter().cloned())
        .collect()
}

impl Ui {
    /// Select on a podcast row (keys starting `pod_`); None for other keys.
    pub(crate) fn podcast_key(&mut self, m: &mut AppModel, key: &str) -> Option<Effect> {
        if !key.starts_with("pod_") {
            return None;
        }
        let (kind, arg) = key.split_once(':').unwrap_or((key, ""));
        let online = online(self);
        let v = &mut self.podcasts;
        Some(match kind {
            "pod_refresh" if !online => {
                self.flash("Connect to Wi-Fi to check for new episodes");
                Effect::None
            }
            "pod_refresh" => Effect::PodcastRefresh,
            "pod_export" => Effect::PodcastExport,
            "pod_subscriptions" => { Self::go(m, Screen::PodcastSubscriptions, ""); Effect::None }
            "pod_recent" => { Self::go(m, Screen::PodcastRecent, ""); Effect::None }
            "pod_downloads" => { Self::go(m, Screen::PodcastDownloads, ""); Effect::None }
            "pod_history" => { Self::go(m, Screen::PodcastHistory, ""); Effect::None }
            "pod_queue" => { Self::go(m, Screen::PodcastQueue, ""); Effect::None }
            "pod_enqueue_next" => { if v.state.enqueue(arg, true) { v.dirty = true; self.flash("Added to Up Next"); } Effect::None }
            "pod_enqueue" => { if v.state.enqueue(arg, false) { v.dirty = true; self.flash("Added to queue"); } Effect::None }
            "pod_queue_remove" => { v.state.remove_from_queue(arg); v.dirty = true; Effect::None }
            "pod_speed_down" | "pod_speed_up" => {
                let current = v.state.speed_percent;
                let next = if kind == "pod_speed_down" { current.saturating_sub(5).max(50) } else { current.saturating_add(5).min(200) };
                if v.state.set_speed_percent(next) { v.dirty = true; }
                Effect::SetPodcastSpeed(v.state.speed_percent)
            }
            "pod_speed_current" => Effect::None,
            "pod_show" => {
                Self::go(m, Screen::PodcastShow, arg);
                Effect::None
            }
            "pod_ep" => {
                Self::go(m, Screen::PodcastEpisode, arg);
                Effect::None
            }
            "pod_play" => {
                Self::go(m, Screen::NowPlaying, "");
                Effect::PlayEpisode(arg.into())
            }
            "pod_played" => {
                if v.state.mark_played(arg) {
                    v.dirty = true;
                    self.flash("Marked as played");
                }
                Effect::None
            }
            "pod_download" => {
                if v.state.want(arg) {
                    v.dirty = true;
                }
                if !online {
                    self.flash("Downloads when the player is on Wi-Fi");
                }
                Effect::PodcastDownload
            }
            // Audio on the card is asked about first; a download that has
            // not finished is cancelled at once.
            "pod_delete" if v.is_on_card(arg) => {
                m.navigation.context_key = Some(arg.into());
                Self::open_modal(m, Modal::Confirm(ConfirmAction::DeleteEpisode));
                Effect::None
            }
            "pod_delete" => Effect::DeleteEpisode(arg.into()),
            _ => Effect::None,
        })
    }

    /// Delete confirmed: back to the show, the episode's audio goes.
    pub(crate) fn delete_episode(&mut self, m: &mut AppModel, id: String) -> Effect {
        Self::back(m);
        self.flash("Episode deleted");
        Effect::DeleteEpisode(id)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn episode_page_keeps_resume_and_download_actions_podcast_specific() {
        let episode = Episode { id:"ep-1".into(), title:"Episode".into(), published:0, duration_s:600, url:"https://example.test/ep.mp3".into(), length:1000, mime:"audio/mpeg".into(), description:"Description".into() };
        let show = Show { feed:"https://example.test/feed".into(), title:"Show".into(), folder:"Show".into(), episodes:vec![episode], ..Default::default() };
        let mut view = PodcastsView { shows:vec![show], card:true, ..Default::default() };
        view.on_card.insert("ep-1".into());
        view.state.listened("ep-1", 30_000, 600_000);
        let blocks = episode_page(&view, "ep-1");
        match &blocks[1] { Block::Actions(rows) => assert_eq!(rows[0].label, "Resume"), _ => panic!("actions block expected") }
        match &blocks[3] {
            Block::Actions(rows) => assert_eq!(rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["Slower", "1.50×", "Faster"]),
            _ => panic!("podcast speed controls expected"),
        }
        assert_eq!(view.heard(&view.shows[0].episodes[0]), 0.05);
        let ui = Ui { podcasts: view, ..Default::default() };
        let home = AppModel { screen: Screen::Podcasts, ..Default::default() };
        assert_eq!(page(&ui, &home).rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
            ["pod_recent", "pod_subscriptions", "pod_downloads", "pod_history", "pod_queue", "pod_refresh"]);
        let mut queued = ui;
        queued.podcasts.state.enqueue("ep-1", false);
        let queue = AppModel { screen: Screen::PodcastQueue, ..Default::default() };
        assert_eq!(page(&queued, &queue).rows[0].key, "pod_ep:ep-1");
    }
}
