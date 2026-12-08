mod loader;
pub mod gif;
mod native;
mod video;
pub use native::{
    convert_pcm, crossfade_pcm, decode_image, embedded_lyrics, external_artwork, folder_artwork,
    folder_artwork_candidates, initialize_logging, logo_image, runtime_components,
    runtime_components_if_loaded, version, Cancel, Chapter, Decoder, DspConfig, MediaFile,
    Metadata, OutputSpec, Pcm,
};
pub use video::{video_thumbnail, Picture, Video, VideoInfo};
pub use gif::{GifAnimation, MAX_GIF_DECODED_BYTES, MAX_GIF_FILE_BYTES, MAX_GIF_FRAMES, MAX_GIF_HEIGHT, MAX_GIF_WIDTH};
