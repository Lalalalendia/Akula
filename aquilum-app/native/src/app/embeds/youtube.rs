use super::{Inner, media};
use crate::ui::editor::resolve::{Fetch, Media};

pub(super) fn preview(inner: &Inner, source: &str, wiki: bool) -> Option<Fetch<Media>> {
    let id = (!wiki).then(|| crate::video::youtube::video_id(source)).flatten()?;
    if let Some(offline) = super::offline_video::existing(inner, id) { return Some(offline); }
    #[cfg(all(windows, any(feature = "video-ui-e2e", feature = "video-tools-gui-e2e")))]
    return Some(blank_preview());
    let picture = crate::video::youtube::thumbnail_url(id)
        .and_then(|url| media::download(inner, &url))
        .and_then(|path| crate::images::picture(&path));
    let natural = picture.as_ref().map_or((0, 0), |p| p.natural);
    Some(Fetch::Ready(Media {
        image: picture.map(|p| p.image), natural,
        video: true, path: None,
    }))
}

// GUI acceptance must never fetch a thumbnail from the network. The caller
// below still selects this preview only under the original Windows test flags.
#[cfg(any(test, all(windows, any(feature = "video-ui-e2e", feature = "video-tools-gui-e2e"))))]
fn blank_preview() -> Fetch<Media> {
    Fetch::Ready(Media { image: None, natural: (0, 0), video: true, path: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonshipping_preview_is_ready_without_image_or_file() {
        let Fetch::Ready(media) = blank_preview() else {
            panic!("GUI acceptance needs a ready preview");
        };
        assert!(media.video);
        assert!(media.image.is_none());
        assert_eq!(media.natural, (0, 0));
        assert!(media.path.is_none());
    }
}
