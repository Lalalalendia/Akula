use super::{Action,Page,filter::{self,Category}};
use super::super::super::layout;
use crate::i18n::t;
use masonry::{core::NewWidget,widgets::Flex};

impl Page {
    pub(super) fn listing(&mut self,mut body:Flex)->Flex {
        body=body.with_fixed(self.button("musicCollection.scan",Action::Scan,true));
        let categories=Category::ALL.map(|category|{
            let label=t(category.key());
            let caption=self.snapshot.as_ref().map_or(label.clone(),|snapshot|
                format!("{label} ({})",snapshot.controls.iter().enumerate()
                    .filter(|(index,c)|snapshot.distinct(*index)&&category.includes(&c.name)).count()));
            (category,caption)
        });
        // Keep the full set of actual controls; category labels only filter the display.
        for pair in categories.chunks_exact(2){
            let mut row=Flex::row();
            for (category,caption) in pair {
                row=row.with_fixed(self.caption_button(caption,Action::Filter(*category),self.category==*category));
            }
            body=body.with_fixed(NewWidget::new(row));
        }
        let Some(snapshot)=self.snapshot.as_ref() else{return body;};
        body=body.with_fixed(layout::label(&snapshot.window.title))
            .with_fixed(layout::label(&t("musicCollection.distinct")));
        let rows:Vec<_>=snapshot.controls.iter().enumerate()
            .filter(|(index,c)|snapshot.distinct(*index)&&self.category.includes(&c.name))
            .map(|(index,c)|(index,filter::description(c))).collect();
        if rows.is_empty(){
            let key=if self.category==Category::All{"musicCollection.empty"}else{"musicCollection.filterEmpty"};
            body=body.with_fixed(layout::label(&t(key)));
        }
        for (index,caption) in rows {
            let row=Flex::row().with(layout::label(&caption),1.0)
                .with_fixed(self.button("musicCollection.select",Action::Choose(index),false));
            body=body.with_fixed(NewWidget::new(row));
        }
        body
    }
}
