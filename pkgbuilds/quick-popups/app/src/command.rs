//! Running other programs, without blocking and without leaving zombies
//! (GLib reaps them).

use std::ffi::OsStr;

use gtk4::prelude::*;
use gtk4::{gio, glib};

fn start(argv: &[&str], flags: gio::SubprocessFlags) -> Option<gio::Subprocess> {
    let args: Vec<&OsStr> = argv.iter().map(OsStr::new).collect();
    gio::Subprocess::newv(&args, flags)
        .inspect_err(|err| eprintln!("can't run {}: {err}", argv[0]))
        .ok()
}

/// Starts a program right away; the future gives its output, if it succeeds.
pub fn output_bytes(argv: &[&str]) -> impl Future<Output = Option<glib::Bytes>> + use<> {
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let process = start(argv, flags);
    async move {
        let process = process?;
        let (stdout, _) = process.communicate_future(None).await.ok()?;
        stdout.filter(|_| process.is_successful())
    }
}

/// The same as text; empty if the program fails.
pub fn output(argv: &[&str]) -> impl Future<Output = String> + use<> {
    let bytes = output_bytes(argv);
    async move {
        let bytes = bytes.await;
        bytes.map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned())
    }
}

/// Runs a program to its end; whether it succeeded.
pub async fn run(argv: &[&str]) -> bool {
    match start(argv, silent()) {
        Some(process) => process.wait_check_future().await.is_ok(),
        None => false,
    }
}

/// Starts a program and leaves it to itself.
pub fn spawn(argv: &[&str]) {
    start(argv, silent());
}

/// Opens an app in a systemd scope of its own, so it isn't part of our
/// service and survives when that restarts.
pub fn launch(argv: &[&str]) {
    let scope = ["systemd-run", "--user", "--scope", "--quiet", "--collect", "--slice=app.slice", "--"];
    spawn(&[&scope, argv].concat());
}

fn silent() -> gio::SubprocessFlags {
    gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE
}

/// A running program's output, line by line. Stops it when dropped.
pub struct Lines {
    process: gio::Subprocess,
    stream: gio::DataInputStream,
}

impl Lines {
    pub fn of(argv: &[&str]) -> Option<Self> {
        let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
        let process = start(argv, flags)?;
        let stream = gio::DataInputStream::new(&process.stdout_pipe()?);
        Some(Self { process, stream })
    }

    pub async fn next(&self) -> Option<String> {
        let line = self.stream.read_line_future(glib::Priority::DEFAULT).await;
        Some(String::from_utf8_lossy(&line.ok()??).into_owned())
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        self.process.force_exit();
    }
}
