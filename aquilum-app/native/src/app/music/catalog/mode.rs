use super::{links,search_url};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(in super::super) enum Mode {Search,Current,Link}

impl Mode {
    pub(in super::super) fn target(self,input:&str)->Option<String> {
        match self {Self::Link=>links::clean(input),_=>search_url(input)}
    }
    pub(in super::super) fn title(self)->&'static str {
        match self {Self::Link=>"musicCatalog.link",_=>"musicCatalog.open"}
    }
    pub(super) fn hint(self)->&'static str {
        match self {Self::Link=>"musicCatalog.linkHint",_=>"musicCatalog.hint"}
    }
    pub(super) fn submit(self)->&'static str {
        match self {Self::Link=>"musicCatalog.linkSubmit",_=>"musicCatalog.submit"}
    }
    pub(super) fn explanation(self)->&'static str {
        match self {Self::Link=>"musicCatalog.linkExplanation",_=>"musicCatalog.explanation"}
    }
    pub(super) fn rule(self)->&'static str {
        match self {Self::Link=>"musicCatalog.linkRule",_=>"musicCatalog.rule"}
    }
    pub(super) fn invalid(self)->&'static str {
        match self {Self::Link=>"musicCatalog.linkInvalid",_=>"musicCatalog.invalid"}
    }
}
