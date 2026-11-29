use super::*;

impl TextEditor {
    #[cfg(test)]
    pub(crate) fn video_points_for_test(&self, offset: usize) -> Option<(Point, Point)> {
        let i = self.doc.at_offset(offset);
        let paragraph = self.doc.paragraph(i);
        let View::Media(view) = &paragraph.embed?.view else { return None };
        let button = view.toolbar_items().into_iter()
            .find(|(item, _)| *item == Some(MediaHit::Transcript))?.1;
        let shift = masonry::kurbo::Vec2::new(self.shift().x, self.doc.top(i));
        Some((view.frame.center() + shift, button.center() + shift))
    }
}
