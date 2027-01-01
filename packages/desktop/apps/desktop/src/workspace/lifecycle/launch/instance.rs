//! The claim that keeps one copy of the app per data folder.

/// Whether this launch is the running copy; false once another copy took it over.
pub fn claim() -> bool {
    let id = super::instance_id();
    #[cfg(target_os = "linux")]
    if !super::trace::relaunched() && handed_over(&id) {
        return false;
    }
    rune::single_instance(&id)
}

/// Hands this launch to a running copy. `rune::single_instance` does too, but replaces a copy that
/// doesn't answer within 50 ms, which one that is swapped out or short of CPU doesn't: both then
/// run, and this one without the profile.
#[cfg(target_os = "linux")]
fn handed_over(id: &str) -> bool {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    use rune_shell::open_url::instance::{handoff, linux};

    /// A copy silent for this long is hung.
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

    // Refused at once when the copy that made the socket is gone.
    let Some(Ok(mut running)) = linux::socket_path(id).map(UnixStream::connect) else { return false };
    let mut answer = [0];
    running.set_read_timeout(Some(PATIENCE)).is_ok()
        && running.write_all(&handoff::message()).is_ok()
        && running.read_exact(&mut answer).is_ok()
        && answer == [handoff::ACCEPTED]
}
