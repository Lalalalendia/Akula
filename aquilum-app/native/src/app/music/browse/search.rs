use super::Browser;
use akula_music_storage::external::report::history::MAX_SEARCH_BYTES;

impl Browser {
    pub(in super::super) fn edit(&mut self,text:&str)->bool {
        if !self.view.editable(){return false;}
        let invalid=text.len()>MAX_SEARCH_BYTES || text.contains('\0');
        let mut end=text.len().min(MAX_SEARCH_BYTES);
        while !text.is_char_boundary(end){end-=1;}
        self.view.draft=text[..end].replace('\0',"");
        self.view.export=Default::default();
        self.view.invalid=invalid;self.view.dirty=true;true
    }
}
