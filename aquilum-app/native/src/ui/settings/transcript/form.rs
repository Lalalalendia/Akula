use super::{Button, Editor, card::message, label};
use crate::i18n::t_with;
use crate::ui::editor::TextEditor;
use crate::ui::handle::Handle;
use crate::ui::scroll::ScrollArea;
use crate::ui::style;
use crate::ui::widgets::{TextButton, Variant};
use masonry::core::{NewWidget, PropertySet};
use masonry::layout::Length;
use masonry::properties::types::CrossAxisAlignment;
use masonry::properties::{Gap, Padding};
use masonry::widgets::{Flex, SizedBox};

impl Editor {
    pub(super) fn edit_form(&mut self, at: &str, busy: bool, draft: String) -> NewWidget<Flex> {
        let heading = t_with("settings.system.speech.transcriptEditAt", &[("time", at)]);
        let mut body = Flex::column()
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(message(&heading));
        if !busy {
            let input = NewWidget::new(TextEditor::new(&draft).styled(|| style::ui_text(20.0)))
                .with_class(style::FIELD);
            self.input = Some(Handle::of(&input));
            let input = NewWidget::new(ScrollArea::new(input));
            let input = NewWidget::new(SizedBox::new(input).height(Length::px(70.0)))
                .with_class(style::CARD)
                .with_props(PropertySet::new().with(Padding::all(Length::px(8.0))));
            let commands = Flex::row()
                .with_fixed(self.button(Button::Save, label("transcriptSave"), Variant::Primary))
                .with_fixed(self.button(
                    Button::Discard,
                    label("transcriptDiscard"),
                    Variant::Ghost,
                ));
            body = body.with_fixed(input).with_fixed(spaced(commands));
        }
        spaced(body)
    }

    pub(super) fn button(
        &mut self,
        action: Button,
        title: String,
        variant: Variant,
    ) -> NewWidget<TextButton> {
        let widget = NewWidget::new(TextButton::new(title, variant));
        self.buttons.insert(widget.id(), action);
        widget
    }
}

pub(super) fn spaced(flex: Flex) -> NewWidget<Flex> {
    NewWidget::new(flex).with_props(
        PropertySet::new()
            .with(Gap::new(Length::px(6.0)))
            .with(Padding::all(Length::px(6.0))),
    )
}
