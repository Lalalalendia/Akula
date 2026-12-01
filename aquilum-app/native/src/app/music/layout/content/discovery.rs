use super::super::{Action,Ids,Intent,Model,button};
use crate::i18n::t;
use masonry::widgets::Flex;

pub(super) fn offer(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    if model.idle() {
        body=body.with_fixed(button(&t("musicPreview.list"),Action::Worker(Intent::List),ids));
    } else if model.can_reconnect() {
        body=body.with_fixed(button(&t("musicPreview.reconnect"),Action::Worker(Intent::Reconnect),ids));
    }
    body
}
