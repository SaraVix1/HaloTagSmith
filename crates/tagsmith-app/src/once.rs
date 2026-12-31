//! One Tagsmith at a time: started again, it hands its folder to the one that
//! runs, which comes to the front.
//!
//! The one that runs holds a lock on a file, which the system lets go of
//! however it ends. Beside it stands where it listens (this computer only) and
//! a secret, so that nobody else's program can talk to it.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use iced::window;
use iced::Task;

/// What a second start hands over.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Call {
    pub folder: Option<PathBuf>,
    /// Its version: another one may have been installed meanwhile.
    pub version: String,
    /// The desktop's leave to come to the front (Wayland).
    pub pass: String,
}

/// Held for as long as this is the one that runs.
static LOCK: Mutex<Option<File>> = Mutex::new(None);

pub struct Line {
    listener: TcpListener,
    secret: String,
}

pub enum Start {
    /// The only one. Without a line, it can't be called.
    First(Option<Line>),
    /// Another one runs, and has been told.
    HandedOver,
}

pub fn start(dir: &Path, call: &Call) -> Start {
    // The other one may just be starting, or ending.
    for _ in 0..30 {
        match lock(dir) {
            Ok(Some(file)) => {
                let line = listen(dir).map_err(|e| eprintln!("Can't listen for a second start: {e}")).ok();
                *LOCK.lock().unwrap() = Some(file);
                return Start::First(line);
            }
            Ok(None) if hand_over(dir, call).is_ok() => return Start::HandedOver,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            // A disk that knows no locks: better two than none.
            Err(_) => break,
        }
    }
    Start::First(None)
}

/// Let the next one be the one that runs: this one is about to end.
pub fn let_go() {
    *LOCK.lock().unwrap() = None;
}

fn lock(dir: &Path) -> std::io::Result<Option<File>> {
    std::fs::create_dir_all(dir)?;
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("running.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

fn listen(dir: &Path) -> std::io::Result<Line> {
    use std::hash::{BuildHasher, RandomState};
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let secret = format!("{:016x}{:016x}", RandomState::new().hash_one(1), RandomState::new().hash_one(2));
    // Only this user may read it (a new file each time, which `tempfile` makes so).
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    write!(file, "{} {secret}", listener.local_addr()?.port())?;
    file.persist(dir.join("running"))?;
    Ok(Line { listener, secret })
}

fn hand_over(dir: &Path, call: &Call) -> std::io::Result<()> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let at = std::fs::read_to_string(dir.join("running"))?;
    let (port, secret) = at.split_once(' ').ok_or_else(bad)?;
    let port: u16 = port.parse().map_err(|_| bad())?;
    let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(1))?;
    s.set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut all = format!("{secret}\n{}\n{}\n", call.version, call.pass).into_bytes();
    if let Some(f) = &call.folder {
        all.extend(bytes(f));
    }
    s.write_all(&all)?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut answer = [0; 2];
    s.read_exact(&mut answer)?;
    if &answer == b"ok" { Ok(()) } else { Err(bad()) }
}

impl Line {
    /// Wait for the next second start.
    fn next(&self) -> Option<Call> {
        loop {
            let (s, _) = self.listener.accept().ok()?;
            if let Some(call) = self.read(s) {
                return Some(call);
            }
        }
    }

    fn read(&self, mut s: TcpStream) -> Option<Call> {
        s.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        let mut all = Vec::new();
        (&s).take(64 * 1024).read_to_end(&mut all).ok()?;
        let mut parts = all.splitn(4, |b| *b == b'\n');
        let mut text = || parts.next().map(|p| String::from_utf8_lossy(p).into_owned());
        if text()? != self.secret {
            return None;
        }
        let (version, pass) = (text()?, text()?);
        let folder = parts.next().filter(|f| !f.is_empty()).map(path);
        s.write_all(b"ok").ok()?;
        Some(Call { folder, version, pass })
    }

    /// Every second start, for as long as the app runs.
    pub fn calls(self) -> Task<Call> {
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            while let Some(call) = self.next() {
                if tx.unbounded_send(call).is_err() {
                    break;
                }
            }
        });
        Task::stream(rx)
    }
}

#[cfg(unix)]
fn bytes(p: &Path) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(p.as_os_str()).to_vec()
}

#[cfg(unix)]
fn path(b: &[u8]) -> PathBuf {
    <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b).into()
}

#[cfg(not(unix))]
fn bytes(p: &Path) -> Vec<u8> {
    p.to_string_lossy().into_owned().into_bytes()
}

#[cfg(not(unix))]
fn path(b: &[u8]) -> PathBuf {
    String::from_utf8_lossy(b).into_owned().into()
}

/// The desktop's leave, given to a program it starts.
pub fn pass() -> String {
    std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default().replace('\n', "")
}

/// Bring the window to the front.
pub fn to_front<T: Send + 'static>(pass: String) -> Task<T> {
    window::latest().and_then(move |id| {
        let pass = pass.clone();
        window::run(id, move |w| raise(w, &pass)).then(move |raised| {
            if raised {
                return Task::none();
            }
            // On Wayland without a pass only the last of these does something:
            // the taskbar points at the window.
            Task::batch([
                window::minimize(id, false),
                window::gain_focus(id),
                window::request_user_attention(id, Some(window::UserAttention::Informational)),
            ])
        })
    })
}

#[cfg(not(target_os = "linux"))]
fn raise(_: &dyn window::Window, _: &str) -> bool {
    false
}

/// On Wayland a window can't take the front by itself, and winit has no call
/// to use a pass for a window that is already there.
#[cfg(target_os = "linux")]
fn raise(w: &dyn window::Window, pass: &str) -> bool {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
    use wayland_client::backend::{Backend, ObjectId};
    use wayland_client::globals::{registry_queue_init, GlobalListContents};
    use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
    use wayland_client::{delegate_noop, Connection, Dispatch, Proxy, QueueHandle};
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

    struct Nothing;
    delegate_noop!(Nothing: XdgActivationV1);
    impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
        fn event(
            _: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    let (Ok(display), Ok(handle)) = (w.display_handle(), w.window_handle()) else { return false };
    let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(handle)) = (display.as_raw(), handle.as_raw())
    else {
        return false;
    };
    if pass.is_empty() {
        return false;
    }
    let activate = || -> Option<()> {
        // SAFETY: both pointers are winit's, for a window that is open: iced
        // calls this on the window's own thread, with the window at hand. The
        // connection made from it is a guest's, and doesn't close it.
        let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) });
        let surface = unsafe { ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast()) }.ok()?;
        let surface = WlSurface::from_id(&conn, surface).ok()?;
        let (globals, queue) = registry_queue_init::<Nothing>(&conn).ok()?;
        let activation: XdgActivationV1 = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
        activation.activate(pass.into(), &surface);
        activation.destroy();
        conn.flush().ok()
    };
    activate().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test: the lock is one for the whole program.
    #[test]
    fn a_second_start_calls_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let call = Call { folder: Some("/music/A\nB ஒலி".into()), version: "2".into(), pass: "leave".into() };
        let Start::First(Some(line)) = start(dir.path(), &Call::default()) else { panic!("the first runs") };
        assert!(lock(dir.path()).unwrap().is_none(), "held");

        // Another program, without the secret, is not listened to.
        let port = line.listener.local_addr().unwrap().port();
        let first = std::thread::spawn(move || (line.next(), line.next(), line));
        let mut other = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        other.write_all(b"guess\n2\n\n/etc").unwrap();
        other.shutdown(std::net::Shutdown::Write).unwrap();
        assert_eq!(other.read(&mut [0; 2]).unwrap_or(0), 0);

        assert!(matches!(start(dir.path(), &call), Start::HandedOver));
        assert!(matches!(start(dir.path(), &Call::default()), Start::HandedOver));
        let (one, two, _line) = first.join().unwrap();
        assert_eq!((one, two), (Some(call), Some(Call::default())));

        // Before it starts itself again, it lets go.
        let_go();
        assert!(matches!(start(dir.path(), &Call::default()), Start::First(Some(_))));
        let_go();
    }
}
