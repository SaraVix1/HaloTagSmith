//! Listening to the file being edited. The sound device is open only while a
//! file is loaded.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};

/// What the player is doing, for showing it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Now {
    pub path: Option<PathBuf>,
    pub playing: bool,
    pub position: Duration,
    /// Unknown for some damaged files.
    pub length: Option<Duration>,
    pub error: Option<String>,
}

enum Command {
    Load { path: PathBuf, at: Duration, playing: bool },
    Pause(bool),
    Seek(Duration),
    Volume(f32),
    /// Close the file and the device, then answer.
    Stop(Sender<()>),
}

/// Files with no decoder (yet).
pub fn can_play(path: &Path) -> bool {
    !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("opus"))
}

#[derive(Clone)]
pub struct Player {
    now: Arc<Mutex<Now>>,
    /// The thread that plays; started with the first file.
    thread: Arc<Mutex<Option<Sender<Command>>>>,
    /// 0 to 1, kept for the files to come.
    volume: Arc<Mutex<f32>>,
}

impl Default for Player {
    fn default() -> Player {
        Player { now: Arc::default(), thread: Arc::default(), volume: Arc::new(Mutex::new(1.0)) }
    }
}

impl Player {
    pub fn now(&self) -> Now {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn load(&self, path: PathBuf, at: Duration, playing: bool) {
        // Shown at once, though opening a large file can take a moment.
        self.set(|n| *n = Now { path: Some(path.clone()), playing, position: at, ..Default::default() });
        self.send(Command::Load { path, at, playing });
    }

    pub fn pause(&self, on: bool) {
        self.set(|n| n.playing = !on);
        self.send(Command::Pause(on));
    }

    pub fn seek(&self, to: Duration) {
        let now = self.now();
        // At its end the file was closed: open it again there.
        if let Some(path) = now.path.filter(|_| !now.playing && now.position.is_zero()) {
            return self.load(path, to, false);
        }
        self.set(|n| n.position = to);
        self.send(Command::Seek(to));
    }

    pub fn volume(&self) -> f32 {
        *self.volume.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_volume(&self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        *self.volume.lock().unwrap_or_else(|e| e.into_inner()) = v;
        if self.thread.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            self.send(Command::Volume(v));
        }
    }

    pub fn stop(&self) {
        let _ = self.close();
    }

    /// Stop, and wait until the file is closed: Windows can't change an open
    /// file, and elsewhere the sound would break up.
    pub fn release(&self) {
        if let Some(done) = self.close() {
            let _ = done.recv_timeout(Duration::from_secs(5));
        }
    }

    fn close(&self) -> Option<Receiver<()>> {
        self.now().path?;
        self.set(|n| *n = Now::default());
        let (tx, rx) = channel();
        self.send(Command::Stop(tx));
        Some(rx)
    }

    fn set(&self, f: impl FnOnce(&mut Now)) {
        f(&mut self.now.lock().unwrap_or_else(|e| e.into_inner()));
    }

    fn send(&self, c: Command) {
        let mut thread = self.thread.lock().unwrap_or_else(|e| e.into_inner());
        let tx = thread.get_or_insert_with(|| {
            let (tx, rx) = channel();
            let (now, volume) = (self.now.clone(), self.volume.clone());
            // (Without a thread, `send` fails and nothing plays.)
            let _ = std::thread::Builder::new().name("player".into()).spawn(move || run(rx, now, volume));
            tx
        });
        let _ = tx.send(c);
    }
}

struct Loaded {
    path: PathBuf,
    sound: rodio::Player,
    // After `sound`: dropping it closes the device and the file.
    _device: MixerDeviceSink,
}

fn open(path: &Path, volume: f32) -> Result<(Loaded, Option<Duration>), String> {
    let file = File::open(path).map_err(|e| format!("Can't open the file: {e}"))?;
    // A damaged file can make a decoder panic.
    let source = std::panic::catch_unwind(|| Decoder::try_from(file));
    let source = source.ok().and_then(Result::ok).ok_or("This file can't be played.")?;
    // The file's own count first: decoders guess wrong for some MP3s.
    let length = tagsmith_core::edit::length(path).or_else(|| source.total_duration().filter(|d| !d.is_zero()));
    let device = DeviceSinkBuilder::open_default_sink();
    let mut device = device.map_err(|_| "No sound output found.")?;
    device.log_on_drop(false);
    let sound = rodio::Player::connect_new(device.mixer());
    sound.pause();
    sound.set_volume(heard(volume));
    sound.append(source);
    Ok((Loaded { path: path.to_path_buf(), sound, _device: device }, length))
}

/// The slider's place as loudness: halfway sounds half as loud.
fn heard(v: f32) -> f32 {
    v * v
}

fn run(commands: Receiver<Command>, now: Arc<Mutex<Now>>, volume: Arc<Mutex<f32>>) {
    let mut loaded: Option<Loaded> = None;
    // What is shown may be about another file already: a command is waiting.
    let show = |path: &Path, f: &dyn Fn(&mut Now)| {
        let mut n = now.lock().unwrap_or_else(|e| e.into_inner());
        if n.path.as_deref() == Some(path) {
            f(&mut n);
        }
    };
    loop {
        let busy = loaded.as_ref().is_some_and(|l| !l.sound.is_paused());
        let next = match busy {
            true => commands.recv_timeout(Duration::from_millis(100)),
            false => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(Command::Load { path, at, playing }) => {
                drop(loaded.take());
                match open(&path, *volume.lock().unwrap_or_else(|e| e.into_inner())) {
                    Ok((l, length)) => {
                        if !at.is_zero() {
                            let _ = l.sound.try_seek(at);
                        }
                        if playing {
                            l.sound.play();
                        }
                        show(&path, &|n| n.length = length);
                        loaded = Some(l);
                    }
                    Err(e) => show(&path, &|n| {
                        n.playing = false;
                        n.error = Some(e.clone());
                    }),
                }
            }
            Ok(Command::Pause(on)) => match &loaded {
                Some(l) if on => l.sound.pause(),
                Some(l) => l.sound.play(),
                None => {}
            },
            Ok(Command::Seek(to)) => {
                if let Some(l) = &loaded {
                    let _ = l.sound.try_seek(to);
                }
            }
            Ok(Command::Volume(v)) => {
                if let Some(l) = &loaded {
                    l.sound.set_volume(heard(v));
                }
            }
            Ok(Command::Stop(done)) => {
                drop(loaded.take());
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if let Some(l) = &loaded {
            if l.sound.empty() {
                // Played to the end: ready to start again.
                show(&l.path, &|n| (n.playing, n.position) = (false, Duration::ZERO));
                loaded = None;
            } else if !l.sound.is_paused() {
                let at = l.sound.get_pos();
                show(&l.path, &|n| n.position = n.length.map_or(at, |len| at.min(len)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as Run;

    /// Every kind Tagsmith opens (made with ffmpeg; skipped without it).
    #[test]
    fn reads_and_seeks_in_every_kind() {
        let dir = tempfile::tempdir().unwrap();
        let mut made = 0;
        for (name, codec) in [
            ("a.mp3", "libmp3lame"),
            ("a.flac", "flac"),
            ("a.m4a", "aac"),
            ("b.m4b", "aac"),
            ("alac.m4a", "alac"),
            ("a.aac", "aac"),
            ("a.ogg", "libvorbis"),
            ("a.wav", "pcm_s16le"),
            ("a.aiff", "pcm_s16be"),
        ] {
            let p = dir.path().join(name);
            let tone = ["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=4", "-ac", "2", "-c:a", codec];
            if !Run::new("ffmpeg").args(tone).arg(&p).status().is_ok_and(|s| s.success()) {
                continue;
            }
            made += 1;
            let mut d = Decoder::try_from(File::open(&p).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
            let rate = u32::from(d.sample_rate()) as f32 * u16::from(d.channels()) as f32;
            println!("{name}: {:?}", d.total_duration());
            if name != "a.aac" {
                let secs = d.total_duration().unwrap_or_else(|| panic!("{name}: no length")).as_secs_f32();
                assert!((secs - 4.0).abs() < 0.2, "{name}: {secs}");
            }
            if let Err(e) = d.try_seek(Duration::from_secs(3)) {
                println!("{name}: no seeking: {e}");
                continue;
            }
            let left = d.count() as f32 / rate;
            assert!((left - 1.0).abs() < 0.2, "{name}: {left}");
        }
        assert!(made == 9 || Run::new("ffmpeg").arg("-version").output().is_err(), "made only {made}");
    }

    /// Needs a sound device; plays silence.
    #[test]
    #[ignore]
    fn keeps_time() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("silent.flac");
        let silence = ["-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=r=44100", "-t", "600"];
        assert!(Run::new("ffmpeg").args(silence).arg(&p).status().unwrap().success());
        let player = Player::default();
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        let near = |want: f32| {
            let n = player.now();
            assert!((n.position.as_secs_f32() - want).abs() < 0.6, "{n:?}, not {want}");
        };
        player.load(p.clone(), Duration::ZERO, true);
        wait(2300);
        near(2.0);
        player.seek(Duration::from_secs(300));
        wait(1100);
        near(301.0);
        player.pause(true);
        wait(1000);
        near(301.0);
        player.pause(false);
        wait(1000);
        near(302.0);
        // What a save does: close, and go on where it was.
        let at = player.now().position;
        let start = std::time::Instant::now();
        player.release();
        println!("closed in {:?}", start.elapsed());
        let open = std::fs::read_dir("/proc/self/fd").map(|d| d.flatten().any(|f| std::fs::read_link(f.path()).is_ok_and(|l| l == p)));
        assert!(!open.unwrap_or(false), "still open");
        player.load(p, at, true);
        wait(1300);
        near(at.as_secs_f32() + 1.0);
        // The end: ready to start again.
        player.seek(Duration::from_millis(599_500));
        wait(1500);
        let n = player.now();
        assert!(!n.playing && n.position.is_zero() && n.error.is_none(), "{n:?}");
    }

    #[test]
    fn a_file_that_cannot_be_played_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bad.mp3");
        std::fs::write(&p, "not music").unwrap();
        let player = Player::default();
        player.load(p.clone(), Duration::ZERO, true);
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while player.now().error.is_none() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        let now = player.now();
        assert!(now.error.is_some() && !now.playing);
        player.release();
        assert_eq!(player.now(), Now::default());
        assert!(!can_play(Path::new("a.OPUS")) && can_play(&p));
    }

    /// After the end nothing is loaded any more, but the bar can be moved.
    #[test]
    fn moving_the_bar_after_the_end_loads_the_file_again() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("ended.mp3");
        std::fs::write(&p, "not music").unwrap();
        let player = Player::default();
        player.set(|n| *n = Now { path: Some(p.clone()), length: Some(Duration::from_secs(9)), ..Default::default() });
        player.seek(Duration::from_secs(3));
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while player.now().error.is_none() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        // (That it can't be played shows that it was opened.)
        assert!(player.now().error.is_some(), "{:?}", player.now());
    }

    /// What the decoder says a real file is long: `TAGSMITH_LENGTH=/a.mp3`.
    #[test]
    #[ignore]
    fn length_of_a_real_file() {
        let p = std::env::var("TAGSMITH_LENGTH").unwrap();
        let source = Decoder::try_from(File::open(&p).unwrap()).unwrap();
        println!("{p}: decoder {:?}, file {:?}", source.total_duration(), tagsmith_core::edit::length(p.as_ref()));
        let mut source = Decoder::try_from(File::open(&p).unwrap()).unwrap();
        source.try_seek(Duration::from_secs(250)).unwrap();
        let (rate, channels) = (source.sample_rate().get() as f64, source.channels().get() as f64);
        println!("left after 250 s: {:.1} s", source.count() as f64 / rate / channels);
    }
}
