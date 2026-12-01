//! Explicitly selected audio-session volume. Independent of GSMTC selection,
//! source labels, PID guesses and the default device's master volume.
use std::fmt;
mod binding; pub mod channel;
pub use binding::Binding;

pub const MAX_SESSIONS:usize=64;
const MAX_ID_BYTES:usize=16*1024;

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Identity {endpoint:String,instance:String}
impl Identity {
    pub fn new(endpoint:String,instance:String)->Option<Self> {
        fn valid(s:&str)->bool {!s.is_empty() && s.len()<=MAX_ID_BYTES && !s.contains('\0')}
        if !valid(&endpoint)||!valid(&instance){return None;}
        Some(Self{endpoint,instance})
    }
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Level(u8);
impl Level {
    pub fn new(percent:u8)->Option<Self> {(percent<=100).then_some(Self(percent))}
    pub fn percent(self)->u8 {self.0}
    pub fn scalar(self)->f32 {f32::from(self.0)/100.0}
    pub fn from_scalar(value:f32)->Option<Self> {
        (value.is_finite() && (0.0..=1.0).contains(&value))
            .then(||Self((value*100.0).round() as u8))
    }
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Status {pub level:Level,pub muted:bool}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Request {Level(Level),Mute(bool)}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Error {TooMany,Ambiguous,Stale,Unconfirmed,InvalidSelection,Exhausted}
impl fmt::Display for Error {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result {write!(f,"{self:?}")}
}
impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_level_and_exact_identity() {
        for p in 0..=100 {
            let level=Level::new(p).unwrap();
            assert_eq!(Level::from_scalar(level.scalar()),Some(level));
            assert_eq!(level.percent(),p);
        }
        for p in 101..=255 {assert!(Level::new(p).is_none());}
        for v in [-0.01,1.01,f32::NAN,f32::INFINITY,f32::NEG_INFINITY] {
            assert!(Level::from_scalar(v).is_none());
        }
        assert!(Identity::new("endpoint".into(),String::new()).is_none());
        assert!(Identity::new("endpoint".into(),"a\0b".into()).is_none());
        assert!(Identity::new("x".repeat(MAX_ID_BYTES+1),"instance".into()).is_none());
        assert_ne!(Identity::new("a".into(),"same".into()),Identity::new("b".into(),"same".into()));
        assert_ne!(Identity::new("a".into(),"Session".into()),Identity::new("a".into(),"session".into()));
    }
}
