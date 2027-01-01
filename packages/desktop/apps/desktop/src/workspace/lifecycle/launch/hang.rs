//! Restarts the app when its UI thread hangs.
//!
//! After a GPU fault a Vulkan driver can stop finishing work without reporting the device lost.
//! Rune draws on the UI thread and waits for an earlier frame there without a time limit. The
//! window freezes, and once the desktop has closed it the process lives on unseen: it holds the
//! profile, and takes every later launch without opening a window.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use opencode_storage::FlushReason;
use rune::diagnostic::DiagnosticCode;
use rune::time::Instant;
use rune_host::watchdog::StallWatchdog;

/// How long one turn of the UI thread runs before Rune reports it.
const STALLED_AFTER: Duration = Duration::from_secs(5);
/// Seconds a reported stall may last on top. Counted one at a time, so a suspended laptop or a
/// stopped process doesn't use them up.
const PATIENCE: u32 = 25;
/// Stalls this soon after the start are left alone: a slow start isn't a hang, and a hang that
/// comes with every start would restart the app forever.
const SETTLE: Duration = Duration::from_secs(60);
/// The most the restart may take before the process ends regardless.
const DEADLINE: Duration = Duration::from_secs(10);

enum Ui {
    Responsive,
    /// Dropping the sender calls off the restart that waits on its receiver.
    Stalled(#[expect(dead_code, reason = "held for its drop")] Sender<()>),
}

static UI: Mutex<Ui> = Mutex::new(Ui::Responsive);

/// Watches the calling thread, which runs the UI, until the guard drops.
pub fn watch() -> Option<StallWatchdog> {
    let started = rune::time::now();
    rune::on_diagnostic(move |d| match d.code() {
        DiagnosticCode::UiStalled => stalled(started),
        DiagnosticCode::UiResumed => enter(Ui::Responsive),
        _ => {}
    });
    // `App::stall_watchdog` has no effect on `rune::run_windows`.
    StallWatchdog::start(STALLED_AFTER)
}

fn enter(ui: Ui) {
    *UI.lock().unwrap_or_else(PoisonError::into_inner) = ui;
}

fn stalled(started: Instant) {
    if started.elapsed() < SETTLE {
        return;
    }
    let (stall, resumed) = channel();
    enter(Ui::Stalled(stall));
    std::thread::Builder::new().name("opencode-hang".into()).spawn(move || restart_unless(&resumed)).ok();
}

fn restart_unless(resumed: &Receiver<()>) {
    for _ in 0..PATIENCE {
        if resumed.recv_timeout(Duration::from_secs(1)) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
    eprintln!("opencode: the UI thread hung, so the app starts again");
    rune::exit_deadline(DEADLINE);
    crate::storage::close_with(FlushReason::Quit);
    rune::release_instance();
    rune::spawn_relaunch();
    rune::exit_deadline(Duration::ZERO);
}
