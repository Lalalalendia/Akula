//! Display-only categorization of visible accessible labels. Never derive
//! an account action from a guessed label, nor hide unclassified rows from All.
use super::Control;
use crate::i18n::t;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum Category {All,Likes,Playlists,Wave}
impl Category {
    pub(super) const ALL:[Self;4]=[Self::All,Self::Likes,Self::Playlists,Self::Wave];
    pub(super) fn key(self)->&'static str {
        match self {
            Self::All=>"musicCollection.all",
            Self::Likes=>"musicCollection.likes",
            Self::Playlists=>"musicCollection.playlists",
            Self::Wave=>"musicCollection.wave",
        }
    }
    pub(super) fn includes(self,name:&str)->bool {
        if self==Self::All{return true;}
        let lower=name.to_lowercase().replace('ё',"е");
        let words:Vec<_>=lower.split(|c:char|!c.is_alphanumeric()).filter(|s|!s.is_empty()).collect();
        match self {
            Self::All=>true,
            Self::Likes=>words.iter().any(|w|matches!(*w,
                "like"|"likes"|"liked"|"unlike"|"dislike"|"dislikes"|"disliked"|
                "favorite"|"favorites"|"favourite"|"favourites"|"нравится"|"понравилось"|
                "понравившиеся"|"любимое"|"любимые"|"избранное"|"избранного") ||
                w.starts_with("лайк") || w.starts_with("дизлайк")),
            Self::Playlists=>words.iter().any(|w|matches!(*w,"playlist"|"playlists")||w.starts_with("плейлист")),
            Self::Wave=>words.windows(2).any(|w|matches!(w,["my","wave"]|
                ["моя","волна"]|["моей","волны"]|["мою","волну"]|["моей","волне"])) ||
                words.iter().any(|w|matches!(*w,"recommendations"|"recommendation"|"рекомендации"|"рекомендаций")),
        }
    }
}
pub(super) fn description(control:&Control)->String {
    let key=match (control.pattern.as_str(),control.state.as_str()){
        ("Toggle","On")=>"musicCollection.stateOn",
        ("Toggle","Off")=>"musicCollection.stateOff",
        ("ExpandCollapse","Expanded")=>"musicCollection.stateExpanded",
        ("ExpandCollapse","Collapsed")=>"musicCollection.stateCollapsed",
        ("Select",_)=>"musicCollection.stateSelect",
        _=>"musicCollection.stateInvoke",
    };
    format!("{} · {}",control.name,t(key))
}
