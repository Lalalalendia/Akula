//! Мелкие элементы оформления: кнопка-иконка (`IconButton.tsx`), кнопка в стиле строки дерева
//! (переключатель базы в подвале), граница с одной стороны.

mod buttons;
mod appear;
mod caption;
mod collapse;
mod document_item;
mod items;
mod kbd;
mod label;
pub(super) mod layout;
mod sash; #[cfg(all(windows,feature="music-control-preview"))] mod seek_bar; #[cfg(all(windows,feature="music-control-preview"))] mod music_artwork;
mod visible;

pub use buttons::*;
pub use appear::*;
pub use caption::{Caption, CaptionAction};
pub use collapse::*;
pub use document_item::*;
pub use items::*;
pub use kbd::kbd;
pub use label::{Font, Label, Leading, Paint, Scale};
pub use layout::*;
pub use sash::{Edge, Edged, Sash, SashAction}; #[cfg(all(windows,feature="music-control-preview"))] pub use seek_bar::{SeekBar,SeekTo}; #[cfg(all(windows,feature="music-control-preview"))] pub use music_artwork::MusicArtwork;
pub use visible::Visible;

pub(super) mod press;
pub use press::{Press, Pressed};
