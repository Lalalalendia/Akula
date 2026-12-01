//! Absolute playback modes for an explicitly selected external media session.
//! Unknown is distinct from off, including on the private wire.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum RepeatMode {Off,Track,List}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum ModeRequest {Shuffle(bool),Repeat(RepeatMode)}

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct PlaybackModes {
    pub shuffle:Option<bool>,
    pub repeat:Option<RepeatMode>,
    pub can_shuffle:bool,
    pub can_repeat:bool,
}

impl PlaybackModes {
    /// Require both an advertised capability and a known reported state.
    /// No implicit toggles, invented defaults, or cross-session fallback.
    pub fn permits(self,request:ModeRequest)->bool {
        match request {
            ModeRequest::Shuffle(_)=>self.can_shuffle && self.shuffle.is_some(),
            ModeRequest::Repeat(_)=>self.can_repeat && self.repeat.is_some(),
        }
    }
}
mod status;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_requires_capability_and_known_state_independently() {
        for can_shuffle in [false,true] {
            for can_repeat in [false,true] {
                for shuffle in [None,Some(false),Some(true)] {
                    for repeat in [None,Some(RepeatMode::Off),Some(RepeatMode::Track),Some(RepeatMode::List)] {
                        let modes=PlaybackModes{shuffle,repeat,can_shuffle,can_repeat};
                        for target in [false,true] {
                            assert_eq!(modes.permits(ModeRequest::Shuffle(target)),can_shuffle && shuffle.is_some());
                        }
                        for target in [RepeatMode::Off,RepeatMode::Track,RepeatMode::List] {
                            assert_eq!(modes.permits(ModeRequest::Repeat(target)),can_repeat && repeat.is_some());
                        }
                    }
                }
            }
        }
    }
}
