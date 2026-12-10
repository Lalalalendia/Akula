//! Compatibility exports for the shared lexical implementation.
pub use crate::text::lexical::morphology::*;
#[cfg(test)]
use crate::text::lexical::morphology::{stem_script};

#[cfg(test)]
mod tests {
    use super::{stem_script, Script};

    #[test]
    fn selects_a_stemmer_only_for_long_single_script_words() {
        assert_eq!(stem_script("машина"), Some(Script::Cyrillic));
        assert_eq!(stem_script("programming"), Some(Script::Latin));
        assert_eq!(stem_script("на"), None);
        assert_eq!(stem_script("дом"), None);
        assert_eq!(stem_script("машинa"), None);
        assert_eq!(stem_script("abc123"), None);
    }
}
