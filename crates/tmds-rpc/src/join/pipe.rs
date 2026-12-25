//! The line between a program and the app: a named pipe on Windows, a socket file elsewhere. Both ends can be ended from outside at any time, also while
//! somebody waits to read or to write: that is what **Stop** needs, whatever the other side does.

use std::io::{self, Read, Write};
use std::sync::Arc;

pub use system::{Listener, connect, has_too_many_rights};

/// Whether this says that nobody listens there any more, and not only that it did not work now.
pub fn is_gone(e: &io::Error) -> bool {
    use io::ErrorKind::{ConnectionRefused, NotFound, PermissionDenied};
    // Not permitted: somebody else has the name by now.
    matches!(e.kind(), NotFound | ConnectionRefused | PermissionDenied)
}

/// Ends a line.
#[derive(Clone)]
pub struct Stopper(Arc<system::Line>);

impl Stopper {
    pub fn stop(&self) {
        self.0.stop();
    }
}

pub struct Reader(Arc<system::Line>);
pub struct Writer(Arc<system::Line>);

impl Read for Reader {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        self.0.read(to)
    }
}

impl Write for Writer {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        self.0.write(from)
    }

    /// Nothing is held here. The system's own way would wait until the other side has read it all.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The two halves of a line, and what ends it.
pub type Ends = (Reader, Writer, Stopper);

fn ends(line: system::Line) -> Ends {
    let line = Arc::new(line);
    (
        Reader(Arc::clone(&line)),
        Writer(Arc::clone(&line)),
        Stopper(line),
    )
}

#[cfg(windows)]
mod system {
    use std::fs::File;
    use std::io::{self, ErrorKind, Write};
    use std::os::windows::fs::{FileExt, OpenOptionsExt};
    use std::os::windows::io::OwnedHandle;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use interprocess::os::windows::named_pipe::pipe_mode::Bytes;
    use interprocess::os::windows::named_pipe::{
        DuplexPipeStream, PipeListener, PipeListenerOptions,
    };
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    use widestring::u16cstr;

    use super::Ends;

    /// Nobody but the owner of the pipe: the user whose program has made it. `P`: nothing is inherited. `ML`: nor a program of the same user that runs with fewer
    /// rights than usual, as a page of a browser does.
    const ONLY_THE_OWNER: &widestring::U16CStr = u16cstr!("D:P(A;;GA;;;OW)S:(ML;;NWNRNX;;;ME)");
    /// `SECURITY_IDENTIFICATION`: whoever is at the other end may ask who we are, and do nothing in our name.
    const ONLY_WHO: u32 = 1 << 16;
    /// `ERROR_PIPE_BUSY`: all places are taken just now. It takes the app a moment to make another.
    const BUSY: Option<i32> = Some(231);
    const BUFFER: u32 = 64 << 10;
    /// How long somebody waits for a place.
    const PATIENCE: Duration = Duration::from_secs(2);

    pub struct Line {
        pipe: File,
        stopped: AtomicBool,
    }

    /// `ERROR_NO_DATA`: there is nothing to read yet.
    const NOTHING_YET: Option<i32> = Some(232);
    /// `ERROR_BROKEN_PIPE`, `ERROR_PIPE_NOT_CONNECTED`: the other end is closed, and everything it has sent was read.
    const CLOSED: [Option<i32>; 2] = [Some(109), Some(233)];

    /// The pipe never makes anybody wait: that is done here, so that it can be ended. Whoever answers at once is met at once, and whoever has said nothing for a
    /// while costs nothing worth speaking of.
    fn nap(since: Instant) {
        let idle = since.elapsed();
        if idle < Duration::from_micros(200) {
            std::thread::yield_now();
        } else {
            let long = match idle.as_secs() {
                0 => 500,
                1..10 => 2_000,
                _ => 10_000,
            };
            std::thread::sleep(Duration::from_micros(long));
        }
    }

    impl Line {
        fn new(pipe: DuplexPipeStream<Bytes>) -> io::Result<Self> {
            // Never without this: the system has no way to end a `read` that waits, so **Stop** would wait for whatever the other side does next, and so would every
            // thread that reads. (`stopping_ends_a_reader_that_waits`)
            pipe.set_nonblocking(true)?;
            let handle = OwnedHandle::try_from(pipe).map_err(|_| ErrorKind::Other)?;
            Ok(Self {
                pipe: handle.into(),
                stopped: AtomicBool::new(false),
            })
        }

        fn is_stopped(&self) -> bool {
            self.stopped.load(Ordering::Relaxed)
        }

        pub fn stop(&self) {
            self.stopped.store(true, Ordering::Relaxed);
        }

        pub fn read(&self, to: &mut [u8]) -> io::Result<usize> {
            let since = Instant::now();
            loop {
                if self.is_stopped() {
                    return Ok(0);
                }
                // `read` and `interprocess` call an empty pipe a closed one. This gives the system's own word; a pipe has no places, and the 0 means nothing.
                match self.pipe.seek_read(to, 0) {
                    Err(e) if e.raw_os_error() == NOTHING_YET => nap(since),
                    Err(e) if CLOSED.contains(&e.raw_os_error()) => return Ok(0),
                    r => return r,
                }
            }
        }

        pub fn write(&self, from: &[u8]) -> io::Result<usize> {
            let since = Instant::now();
            loop {
                if self.is_stopped() {
                    return Err(ErrorKind::BrokenPipe.into());
                }
                // More at once than there is room for would be written in part, or not at all.
                let piece = &from[..from.len().min(BUFFER as usize / 2)];
                match (&self.pipe).write(piece) {
                    // The other side does not read.
                    Ok(0) if !piece.is_empty() => nap(since),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => nap(since),
                    r => return r,
                }
            }
        }
    }

    pub struct Listener {
        pipe: PipeListener<Bytes, Bytes>,
        pub name: String,
    }

    impl Listener {
        /// With a name that nobody can know. It fails if there is a pipe with this name already, whoever has made it.
        pub fn new(random: &str) -> io::Result<Self> {
            Self::named(format!(r"\\.\pipe\tmds-toolkit-{random}"))
        }

        pub fn named(name: String) -> io::Result<Self> {
            let pipe = PipeListenerOptions::new()
                .path(Path::new(&name))
                .nonblocking(true)
                .accept_remote(false)
                .input_buffer_size_hint(BUFFER)
                .output_buffer_size_hint(BUFFER)
                .security_descriptor(Some(SecurityDescriptor::deserialize(ONLY_THE_OWNER)?))
                .create_duplex::<Bytes>()?;
            Ok(Self { pipe, name })
        }

        /// Whoever has come, with the number of their process. `None`: nobody yet.
        pub fn accept(&self) -> io::Result<Option<(Ends, Option<u32>)>> {
            match self.pipe.accept() {
                Ok(pipe) => {
                    let process = pipe.client_process_id().ok();
                    Ok(Some((super::ends(Line::new(pipe)?), process)))
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
                Err(e) => Err(e),
            }
        }
    }

    /// `process`: whose the other end has to be. The file that says so can only be written by this user.
    pub fn connect(name: &str, process: u32) -> io::Result<Ends> {
        if !name.starts_with(r"\\.\pipe\") {
            return Err(ErrorKind::InvalidInput.into());
        }
        // Opened here and not by `interprocess`, which would let the other end act as this user.
        let mut options = File::options();
        options.read(true).write(true).security_qos_flags(ONLY_WHO);
        let since = Instant::now();
        let file = loop {
            match options.open(name) {
                Err(e) if e.raw_os_error() == BUSY && since.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                r => break r?,
            }
        };
        let pipe = DuplexPipeStream::<Bytes>::try_from(OwnedHandle::from(file));
        let pipe = pipe.map_err(|_| ErrorKind::Other)?;
        if pipe.server_process_id()? != process {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(super::ends(Line::new(pipe)?))
    }

    /// Runs as administrator. Nobody else can look into this folder, and to try it is all that can be done without asking the system in its own way.
    pub fn has_too_many_rights() -> bool {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        std::fs::read_dir(Path::new(&root).join(r"System32\config")).is_ok()
    }
}

#[cfg(unix)]
mod system {
    use std::io::{self, ErrorKind, Read, Write};
    use std::net::Shutdown;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::Ends;

    /// What is younger than this is left alone, however dead it looks ([`tidy`]).
    const YOUNG: Duration = Duration::from_secs(10);

    pub struct Line(UnixStream);

    impl Line {
        pub fn stop(&self) {
            let _ = self.0.shutdown(Shutdown::Both);
        }

        pub fn read(&self, to: &mut [u8]) -> io::Result<usize> {
            (&self.0).read(to)
        }

        pub fn write(&self, from: &[u8]) -> io::Result<usize> {
            (&self.0).write(from)
        }
    }

    pub struct Listener {
        socket: UnixListener,
        pub name: String,
    }

    /// Whose this program is: whoever a file belongs to that it has just made.
    fn me(folder: &Path) -> io::Result<u32> {
        let probe = folder.join(format!(".{}", crate::folders::random()));
        std::fs::File::create_new(&probe)?;
        let uid = std::fs::metadata(&probe).map(|m| m.uid());
        let _ = std::fs::remove_file(&probe);
        uid
    }

    /// A folder of this user into which nobody else can look. A socket's path has to be short: about 100 bytes.
    fn folder() -> io::Result<PathBuf> {
        let own = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty());
        let base = own.map_or_else(std::env::temp_dir, PathBuf::from);
        let me = me(&base)?;
        let at = base.join(format!("tmds-toolkit-{me}"));
        match std::fs::DirBuilder::new().mode(0o700).create(&at) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        is_only(&at, me).then_some(at).ok_or_else(|| {
            let text = "somebody else has a folder with the name of ours";
            io::Error::new(ErrorKind::PermissionDenied, text)
        })
    }

    /// Nobody but this user can go in, and it is no link.
    fn is_only(folder: &Path, me: u32) -> bool {
        std::fs::symlink_metadata(folder)
            .is_ok_and(|m| m.is_dir() && m.uid() == me && m.permissions().mode() & 0o077 == 0)
    }

    /// Takes away the sockets of apps that were killed: nobody listens there any more. **But none that is `young`:** a socket has its name a moment before anybody listens to it, and looks
    /// just as dead then. So an app that began at the same time would lose its own. The same goes for the files of [`me`].
    fn tidy(folder: &Path, young: Duration) -> io::Result<()> {
        for old in std::fs::read_dir(folder)?.flatten() {
            let made = old.metadata().and_then(|m| m.modified()).ok();
            let age = made.and_then(|t| t.elapsed().ok());
            if age.is_none_or(|a| a < young) {
                continue;
            }
            let is_dead = UnixStream::connect(old.path())
                .is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused);
            if is_dead {
                let _ = std::fs::remove_file(old.path());
            }
        }
        Ok(())
    }

    impl Listener {
        pub fn new(random: &str) -> io::Result<Self> {
            Self::within(&folder()?, random)
        }

        fn within(folder: &Path, random: &str) -> io::Result<Self> {
            tidy(folder, YOUNG)?;
            let at = folder.join(&random[..12]);
            Self::named(at.to_string_lossy().into_owned())
        }

        pub fn named(name: String) -> io::Result<Self> {
            let socket = UnixListener::bind(&name)?;
            std::fs::set_permissions(&name, std::fs::Permissions::from_mode(0o600))?;
            socket.set_nonblocking(true)?;
            Ok(Self { socket, name })
        }

        pub fn accept(&self) -> io::Result<Option<(Ends, Option<u32>)>> {
            match self.socket.accept() {
                Ok((s, _)) => {
                    s.set_nonblocking(false)?;
                    Ok(Some((super::ends(Line(s)), None)))
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
                Err(e) => Err(e),
            }
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.name);
        }
    }

    pub fn connect(name: &str, _process: u32) -> io::Result<Ends> {
        let at = Path::new(name);
        let folder = at.parent().ok_or(ErrorKind::InvalidInput)?;
        if !is_only(folder, me(folder)?) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(super::ends(Line(UnixStream::connect(at)?)))
    }

    pub fn has_too_many_rights() -> bool {
        me(&std::env::temp_dir()).is_ok_and(|uid| uid == 0)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A folder with a short path, for these sockets alone: whoever looks into the real one knocks at the apps of other tests.
        struct Short(PathBuf);

        impl Short {
            fn new(name: &str) -> Self {
                let at = std::env::temp_dir().join(format!("{name}{}", std::process::id()));
                std::fs::create_dir(&at).expect("a folder");
                Self(at)
            }
        }

        impl Drop for Short {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        /// Nobody listens to a socket that has just got its name. That is no reason to delete it; later it is.
        #[test]
        fn a_young_socket_is_left_alone() {
            let folder = Short::new("ty");
            let dead = folder.0.join("dead");
            drop(UnixListener::bind(&dead).expect("binds"));
            assert!(dead.exists(), "its file stays");
            let lives = Listener::within(&folder.0, &crate::folders::random()).expect("a pipe");
            assert!(dead.exists(), "it may be about to begin");
            tidy(&folder.0, Duration::ZERO).expect("looks");
            assert!(!dead.exists(), "nobody listens there");
            assert!(Path::new(&lives.name).exists());
        }

        /// Many apps that begin at the same moment: each of them has its socket, and it can be reached.
        #[test]
        fn those_that_begin_together_do_not_harm_each_other() {
            let folder = Short::new("tt");
            std::thread::scope(|threads| {
                for _ in 0..8 {
                    threads.spawn(|| {
                        for _ in 0..100 {
                            let one = Listener::within(&folder.0, &crate::folders::random());
                            let one = one.expect("a pipe");
                            UnixStream::connect(&one.name).expect("somebody listens");
                        }
                    });
                }
            });
        }
    }
}
