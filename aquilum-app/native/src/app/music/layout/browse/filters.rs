use super::{Ids,Request,action,choice,t,Flex,NewWidget};
use super::super::super::{browse::View,reports::Period};
use akula_music_storage::external::report::history::Field;

fn fields()->[(Field,&'static str);4] {
    [(Field::Any,"musicPreview.historyAny"),(Field::Track,"musicPreview.track"),
        (Field::Artist,"musicPreview.artist"),(Field::Album,"musicPreview.album")]
}

pub(super) fn render(mut body:Flex,v:&View,ids:&mut Ids)->Flex {
    for pair in Period::ALL.chunks(2) {
        let mut row=Flex::row();
        for &period in pair {
            row=row.with_fixed(action(&choice(t(period.key()),v.period==period),Request::Period(period),ids));
        }
        body=body.with_fixed(NewWidget::new(row));
    }
    for pair in fields().chunks(2) {
        let mut row=Flex::row();
        for &(field,key) in pair {
            row=row.with_fixed(action(&choice(t(key),v.field==field),Request::Field(field),ids));
        }
        body=body.with_fixed(NewWidget::new(row));
    }
    body
}
