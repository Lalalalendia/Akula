use super::super::{Control,MediaStatus};

impl MediaStatus {
    pub fn permits(&self,command:Control)->bool {
        match command {
            Control::Mode(mode)=>self.modes.permits(mode),
            _=>self.capabilities.permits(command),
        }
    }
}
