//! Bounded, pure-Rust GIF animation decoding for the visual-media path.
//!
//! This module deliberately does not adapt GIFs into audio-backed Tracks or
//! the FFmpeg film player. Callers own the animation clock and should drop
//! each yielded frame before requesting the next one.

use std::{
    fs::File,
    io::Read,
    path::Path,
};

use oxideav_gif::{DecodeOptions, GifFile, Playback, PlaybackFrame};

/// Maximum compressed GIF file accepted from removable storage (1 MiB).
pub const MAX_GIF_FILE_BYTES: u64 = 1024 * 1024;
/// Y2 panel width; reject larger logical screens rather than silently allocate.
pub const MAX_GIF_WIDTH: u32 = 480;
/// Y2 panel height; reject larger logical screens rather than silently allocate.
pub const MAX_GIF_HEIGHT: u32 = 360;
/// Maximum decoded source-raster bytes retained by the parsed GIF (8 MiB).
pub const MAX_GIF_DECODED_BYTES: u64 = 8 * 1024 * 1024;
/// Bound animation complexity independently of compressed and decoded byte sizes.
pub const MAX_GIF_FRAMES: u32 = 120;

/// A parsed GIF with explicit resource limits and lazy frame compositing.
///
/// The parser retains bounded source rasters, but the playback iterator
/// composites one RGBA canvas at a time. The caller should not accumulate
/// yielded frames: render one, drop it, then request the next.
pub struct GifAnimation {
    file: GifFile,
}

impl GifAnimation {
    /// Open and parse a GIF without ever reading more than the compressed
    /// input limit plus one byte from the file.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let file = File::open(path.as_ref())
            .map_err(|error| format!("Couldn't open GIF: {error}"))?;
        let mut bytes = Vec::new();
        file.take(MAX_GIF_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Couldn't read GIF: {error}"))?;
        Self::from_bytes(&bytes)
    }

    /// Parse an in-memory GIF using the same input and decoded-data budgets.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_GIF_FILE_BYTES {
            return Err(format!(
                "GIF file exceeds {} byte limit",
                MAX_GIF_FILE_BYTES
            ));
        }

        let options = DecodeOptions::new()
            .with_max_width(MAX_GIF_WIDTH)
            .with_max_height(MAX_GIF_HEIGHT)
            .with_max_pixels(u64::from(MAX_GIF_WIDTH) * u64::from(MAX_GIF_HEIGHT))
            .with_max_bytes(MAX_GIF_DECODED_BYTES)
            .with_max_frames(MAX_GIF_FRAMES);

        let file = oxideav_gif::parse_with(bytes, &options)
            .map_err(|error| format!("Couldn't decode GIF: {error}"))?;
        if !file
            .blocks
            .iter()
            .any(|block| matches!(block, oxideav_gif::Block::Image(_)))
        {
            return Err("GIF contains no image frames".into());
        }
        Ok(Self { file })
    }

    /// Logical-screen dimensions after the parser's bounds checks.
    pub fn dimensions(&self) -> (u16, u16) {
        (self.file.screen_width, self.file.screen_height)
    }

    /// Yield composited frames in source order, preserving GIF disposal,
    /// transparency, and frame delays. This iterator does not loop forever;
    /// the caller decides whether and how to restart it.
    pub fn frames(&self) -> impl Iterator<Item = oxideav_gif::Result<PlaybackFrame>> + '_ {
        Playback::new(&self.file).frames()
    }

    /// Yield frames according to the GIF's NETSCAPE loop metadata. A
    /// no-loop animation plays once; a loop count of zero repeats forever.
    pub fn looping_frames(
        &self,
    ) -> impl Iterator<Item = oxideav_gif::Result<PlaybackFrame>> + '_ {
        Playback::new(&self.file).looping_frames()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_gif_input() {
        assert!(GifAnimation::from_bytes(b"not a gif").is_err());
    }

    #[test]
    fn rejects_input_over_the_compressed_file_limit() {
        let bytes = vec![0u8; MAX_GIF_FILE_BYTES as usize + 1];
        let error = match GifAnimation::from_bytes(&bytes) {
            Err(error) => error,
            Ok(_) => panic!("oversized GIF input was accepted"),
        };
        assert!(error.contains("file exceeds"));
    }

    #[test]
    fn accepts_and_composites_a_small_still_gif() {
        let rgba = [255, 0, 0, 255];
        let bytes = oxideav_gif::encode_rgba8(
            1,
            1,
            &rgba,
            &oxideav_gif::EncodeOptions::default(),
        )
        .expect("encode test GIF");

        let animation = GifAnimation::from_bytes(&bytes).expect("parse test GIF");
        assert_eq!(animation.dimensions(), (1, 1));

        let frame = animation.frames().next().expect("one frame").expect("decode frame");
        assert_eq!(frame.canvas.width, 1);
        assert_eq!(frame.canvas.height, 1);
        assert_eq!(frame.canvas.pixels.as_slice(), &rgba[..]);
    }

    #[test]
    fn streams_animation_frames_with_their_delays() {
        use oxideav_gif::{builder::AnimationBuilder, DisposalMethod, Rgb};

        let file = AnimationBuilder::new(
            2,
            2,
            vec![Rgb::new(255, 0, 0), Rgb::new(0, 255, 0)],
        )
        .loop_forever()
        .add_full_frame(vec![0; 4], 7, DisposalMethod::None)
        .unwrap()
        .add_full_frame(vec![1; 4], 13, DisposalMethod::None)
        .unwrap()
        .build()
        .unwrap();
        let bytes = file.to_bytes().unwrap();
        let animation = GifAnimation::from_bytes(&bytes).unwrap();
        let mut frames = animation.frames();

        let first = frames.next().unwrap().unwrap();
        assert_eq!(first.delay, std::time::Duration::from_millis(70));
        assert_eq!(first.canvas.pixels, [255u8, 0, 0, 255].repeat(4));

        let second = frames.next().unwrap().unwrap();
        assert_eq!(second.delay, std::time::Duration::from_millis(130));
        assert_eq!(second.canvas.pixels, [0u8, 255, 0, 255].repeat(4));
        assert!(frames.next().is_none());
        drop(frames);

        let mut looping = animation.looping_frames();
        assert_eq!(
            looping.next().unwrap().unwrap().canvas.pixels,
            [255u8, 0, 0, 255].repeat(4)
        );
        assert_eq!(
            looping.next().unwrap().unwrap().canvas.pixels,
            [0u8, 255, 0, 255].repeat(4)
        );
        assert_eq!(
            looping.next().unwrap().unwrap().canvas.pixels,
            [255u8, 0, 0, 255].repeat(4)
        );
    }

    #[test]
    fn rejects_animations_over_the_frame_count_limit() {
        use oxideav_gif::{builder::AnimationBuilder, DisposalMethod, Rgb};

        let mut builder = AnimationBuilder::new(1, 1, vec![Rgb::new(0, 0, 0)]);
        for _ in 0..=MAX_GIF_FRAMES {
            builder = builder
                .add_full_frame(vec![0], 1, DisposalMethod::None)
                .expect("append bounded test frame");
        }
        let bytes = builder.build().expect("build oversized animation").to_bytes().expect("encode animation");

        let error = match GifAnimation::from_bytes(&bytes) {
            Err(error) => error,
            Ok(_) => panic!("animation over the frame limit was accepted"),
        };
        assert!(error.contains("max_frames"));
    }

    #[test]
    fn rejects_dimensions_outside_the_y2_display_budget() {
        let width = MAX_GIF_WIDTH + 1;
        let height = 1;
        let rgba = vec![0u8; width as usize * height as usize * 4];
        let bytes = oxideav_gif::encode_rgba8(
            width,
            height,
            &rgba,
            &oxideav_gif::EncodeOptions::default(),
        )
        .expect("encode oversized test GIF");

        let error = match GifAnimation::from_bytes(&bytes) {
            Err(error) => error,
            Ok(_) => panic!("oversized GIF dimensions were accepted"),
        };
        assert!(error.contains("max_width"));
    }
}
