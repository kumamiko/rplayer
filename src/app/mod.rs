mod effects;
pub use effects::{LyricEffects, LyricMotion};
mod app;
mod details;
mod favorites;
pub use favorites::Favorites;
mod library;
#[cfg(any(windows, test))]
pub(crate) mod media;
mod mode;
mod playback;
mod search;
pub use app::*;
pub use details::Details;
pub use library::*;
pub use mode::*;
pub use search::Initials;
