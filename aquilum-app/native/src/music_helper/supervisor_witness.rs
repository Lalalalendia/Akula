use super::*;
impl akula_music::external::ipc::supervisor::Owner for Session {
    fn cancel(&mut self) -> io::Result<()> { Session::cancel(self) }
}

#[test]
#[ignore = "requires source-built Windows music helper from hosted CI"]
fn real_helper_supervisor_handshake_stop_and_reap() {
    use akula_music::external::ipc::supervisor::{Phase, Supervisor, Transport};
    use std::time::Instant;
    let (dir, session) = fixture();
    let mut supervisor = Supervisor::start(move || {
        let mut owner = session;
        let pipes = owner.take_pipes()?;
        Ok(Transport { owner, reader: pipes.output, writer: pipes.input, diagnostics: pipes.diagnostics })
    }, Duration::from_secs(8)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while supervisor.phase() == Phase::Opening {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(supervisor.phase(), Phase::Ready);
    assert!(fs::OpenOptions::new().write(true).open(dir.path().join(HELPER)).is_err());
    supervisor.stop();
    while !supervisor.join_finished() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(supervisor.phase(), Phase::Closed);
    assert!(fs::OpenOptions::new().write(true).open(dir.path().join(HELPER)).is_ok());
    println!("AKULA_MUSIC_SUPERVISOR_REAL_PASS ready=1 reaped=1 pins_released=1 native_sessions=0");
}
