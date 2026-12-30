//! Дочерние процессы, включая те, что ещё ждут первого ответа Сёмы.

use anyhow::{Result, ensure};
use std::{
    fs,
    path::PathBuf,
    process::{Child, Command, ExitStatus},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) static SERVERS: Processes = Processes(Mutex::new(State {
    closing: false,
    children: Vec::new(),
}));

pub(super) struct Processes(Mutex<State>);

#[derive(Default)]
struct State {
    closing: bool,
    children: Vec<Arc<Mutex<Running>>>,
}

pub(super) struct Running {
    child: Option<Child>,
    pid_path: PathBuf,
}

impl Running {
    pub(super) fn exited(&mut self) -> std::io::Result<bool> {
        Ok(self.child.is_none() || self.status()?.is_some())
    }

    pub(super) fn stopped(&self) -> bool {
        self.child.is_none()
    }

    pub(super) fn status(&mut self) -> std::io::Result<Option<ExitStatus>> {
        let Some(child) = self.child.as_mut() else {
            return Ok(None);
        };
        let status = child.try_wait()?;
        if status.is_some() {
            self.clear();
        }
        Ok(status)
    }

    fn clear(&mut self) {
        self.child = None;
        let _ = fs::remove_file(&self.pid_path);
    }

    fn lock_vault(&mut self) {
        use std::io::Write;
        let Some(child) = self.child.as_mut() else {
            return;
        };
        let Some(pipe) = child.stdin.as_mut() else {
            return;
        };
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let fd = pipe.as_raw_fd();
            // The UI must not wait on a stalled or pre-v3 child. Closing
            // this descriptor also revokes access in a v3 server.
            // SAFETY: the live ChildStdin owns fd until this block returns.
            let ok = unsafe {
                let flags = libc::fcntl(fd, libc::F_GETFL);
                flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) >= 0
            };
            if !ok {
                child.stdin.take();
                return;
            }
        }
        if pipe.write_all(b"L").is_err() {
            child.stdin.take();
        }
    }

    fn terminate(&mut self) {
        if self.exited().unwrap_or(false) {
            return;
        }
        if let Some(child) = self.child.as_mut() {
            child.stdin.take();
            #[cfg(unix)]
            // SAFETY: дочерний процесс ещё не забран, поэтому его PID не переиспользован.
            unsafe {
                libc::kill(child.id() as i32, libc::SIGTERM);
            }
            #[cfg(not(unix))]
            let _ = child.kill();
        }
    }

    fn kill(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
            self.clear();
        }
    }
}

impl Processes {
    pub(super) fn spawn(
        &self,
        cmd: &mut Command,
        pid_path: PathBuf,
    ) -> Result<Arc<Mutex<Running>>> {
        let mut state = self.0.lock().unwrap();
        ensure!(!state.closing, "Sema Desk завершает работу");
        let child = cmd.spawn()?;
        let _ = fs::write(&pid_path, child.id().to_string());
        let process = Arc::new(Mutex::new(Running {
            child: Some(child),
            pid_path,
        }));
        state.children.push(process.clone());
        Ok(process)
    }

    pub(super) fn lock_vaults(&self) {
        let children = self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .children
            .clone();
        for process in children {
            process
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lock_vault();
        }
    }

    pub(super) fn stop_one(&self, process: Arc<Mutex<Running>>) {
        Self::stop(std::slice::from_ref(&process));
        self.0
            .lock()
            .unwrap()
            .children
            .retain(|p| !Arc::ptr_eq(p, &process));
    }

    pub(super) fn shutdown(&self) {
        let mut state = self.0.lock().unwrap();
        state.closing = true;
        Self::stop(&state.children);
        state.children.clear();
    }

    fn stop(children: &[Arc<Mutex<Running>>]) {
        for process in children {
            process.lock().unwrap().terminate();
        }
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            if children
                .iter()
                .all(|p| p.lock().unwrap().exited().unwrap_or(false))
            {
                return;
            }
            if Instant::now() >= until {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        for process in children {
            process.lock().unwrap().kill();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn lock_event_reaches_every_owned_pipe() -> Result<()> {
        use std::process::Stdio;
        let dir = std::env::temp_dir().join(format!("sema-vault-events-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let processes = Processes(Mutex::new(State::default()));
        for name in ["first", "second"] {
            processes.spawn(
                Command::new("/bin/cat")
                    .stdin(Stdio::piped())
                    .stdout(fs::File::create(dir.join(name))?),
                dir.join(format!("{name}.pid")),
            )?;
        }
        processes.lock_vaults();
        processes.lock_vaults();
        let start = Instant::now();
        let received = loop {
            if ["first", "second"]
                .iter()
                .all(|n| fs::read(dir.join(n)).is_ok_and(|s| s == b"LL"))
            {
                break true;
            }
            if start.elapsed() > Duration::from_secs(3) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        processes.shutdown();
        fs::remove_dir_all(dir)?;
        assert!(received);
        Ok(())
    }

    #[test]
    fn shutdown_reaps_only_owned_processes() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("sema-processes-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let processes = Processes(Mutex::new(State::default()));
        let mut stranger = Command::new("/bin/sleep").arg("30").spawn()?;
        let result = (|| -> Result<()> {
            let one = processes.spawn(Command::new("/bin/sleep").arg("30"), dir.join("one"))?;
            let two = processes.spawn(Command::new("/bin/sleep").arg("30"), dir.join("two"))?;
            processes.shutdown();
            assert!(one.lock().unwrap().exited()?);
            assert!(two.lock().unwrap().exited()?);
            assert!(!dir.join("one").exists() && !dir.join("two").exists());
            assert!(stranger.try_wait()?.is_none());
            assert!(
                processes
                    .spawn(Command::new("/bin/sleep").arg("30"), dir.join("late"))
                    .is_err()
            );
            Ok(())
        })();
        let _ = stranger.kill();
        let _ = stranger.wait();
        result
    }
}
