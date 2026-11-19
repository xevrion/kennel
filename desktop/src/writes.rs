use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

use async_channel::{Receiver, Sender};
use kennel::state;

// tabs.json is saved on every tab switch and desktop.json on every step of
// a size key held down, and write_whole waits for the disk (a full sync on
// macOS), which would stall the window each time. So those saves go to a
// thread of their own that writes only the newest text for each file, in
// the order they were asked for; `flush` waits for it on the way out. A
// thread that can't start leaves saving as it was, on the caller's thread.
struct Write {
    dir: PathBuf,
    name: &'static str,
    text: Vec<u8>,
    // Told how the write went; dropped unanswered when a newer text for
    // the same file takes its place, since that one's answer is the one
    // that counts.
    done: Option<Sender<io::Result<()>>>,
}

impl Write {
    fn file(&self) -> PathBuf {
        self.dir.join(self.name)
    }
}

struct Queue {
    next: Vec<Write>,
    writing: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    next: Vec::new(),
    writing: false,
});
static MOVED: Condvar = Condvar::new();
static WRITER: OnceLock<bool> = OnceLock::new();

// Writes `text` as the file `name` in `dir` soon. The receiver hears how
// that write went, and closes without a word when a newer save of the same
// file came first, so only the last one says whether saving works.
pub fn soon(dir: &Path, name: &'static str, text: Vec<u8>) -> Receiver<io::Result<()>> {
    let (done, told) = async_channel::bounded(1);
    let write = Write {
        dir: dir.to_path_buf(),
        name,
        text,
        done: Some(done),
    };
    let started = WRITER.get_or_init(|| {
        thread::Builder::new()
            .name("kennel-writer".into())
            .spawn(write_queue)
            .is_ok()
    });
    if !started {
        finish(write);
        return told;
    }
    let mut queue = lock_queue();
    let file = write.file();
    queue.next.retain(|w| w.file() != file);
    queue.next.push(write);
    MOVED.notify_all();
    told
}

// Writes it now, on this thread, after anything queued for the same file
// has been dropped and the write in progress has finished, so an older
// text can never land on top of this one.
pub fn now(dir: &Path, name: &'static str, text: &[u8]) -> io::Result<()> {
    let mut queue = lock_queue();
    queue.next.retain(|w| w.dir != dir || w.name != name);
    while queue.writing {
        queue = MOVED.wait(queue).unwrap_or_else(PoisonError::into_inner);
    }
    // Held while writing, so the writer can't start on a newer save of
    // this file before this one is down.
    let written = write(dir, name, text);
    drop(queue);
    written
}

pub fn flush() {
    let mut queue = lock_queue();
    while !queue.next.is_empty() || queue.writing {
        queue = MOVED.wait(queue).unwrap_or_else(PoisonError::into_inner);
    }
}

fn write(dir: &Path, name: &str, text: &[u8]) -> io::Result<()> {
    state::make_dir(dir)?;
    state::write_whole(&dir.join(name), text)
}

fn finish(mut job: Write) {
    let written = write(&job.dir, job.name, &job.text);
    #[cfg(test)]
    WRITTEN_ON
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((job.file(), thread::current().name().map(String::from)));
    if let Some(done) = job.done.take() {
        let _ = done.try_send(written);
    }
}

fn write_queue() {
    let mut queue = lock_queue();
    loop {
        if queue.next.is_empty() {
            queue = MOVED.wait(queue).unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        let write = queue.next.remove(0);
        queue.writing = true;
        drop(queue);
        finish(write);
        queue = lock_queue();
        queue.writing = false;
        MOVED.notify_all();
    }
}

fn lock_queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

// The thread each queued write of a file happened on, so a test can show it
// was never the one that asked.
#[cfg(test)]
static WRITTEN_ON: Mutex<Vec<(PathBuf, Option<String>)>> = Mutex::new(Vec::new());

#[cfg(test)]
pub fn written_on(file: &Path) -> Vec<Option<String>> {
    let written = WRITTEN_ON.lock().unwrap_or_else(PoisonError::into_inner);
    written
        .iter()
        .filter(|(at, _)| at == file)
        .map(|(_, name)| name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_newest_text_is_the_one_left() {
        let tmp = tempfile::tempdir().unwrap();
        for n in 0..50 {
            let _ = soon(tmp.path(), "a.json", format!("{n}").into_bytes());
        }
        flush();
        assert_eq!(fs::read_to_string(tmp.path().join("a.json")).unwrap(), "49");
        let on = written_on(&tmp.path().join("a.json"));
        assert!(!on.is_empty());
        assert!(
            on.iter().all(|t| t.as_deref() == Some("kennel-writer")),
            "{on:?}"
        );
    }

    // A save made now wins over one still queued for the same file.
    #[test]
    fn a_save_now_is_never_written_over_by_an_older_queued_one() {
        let tmp = tempfile::tempdir().unwrap();
        for n in 0..20 {
            let _ = soon(tmp.path(), "b.json", format!("old {n}").into_bytes());
        }
        now(tmp.path(), "b.json", b"new").unwrap();
        flush();
        assert_eq!(
            fs::read_to_string(tmp.path().join("b.json")).unwrap(),
            "new"
        );
    }

    // A write says how it went to whoever asked: why, when it failed.
    #[test]
    fn a_failed_write_is_told() {
        let tmp = tempfile::tempdir().unwrap();
        let blocked = tmp.path().join("file");
        fs::write(&blocked, "").unwrap();
        // A folder under a file can't be made.
        let told = soon(&blocked.join("under"), "c.json", b"x".to_vec());
        flush();
        assert!(told.try_recv().is_ok_and(|saved| saved.is_err()));
        let fine = soon(tmp.path(), "c.json", b"x".to_vec());
        flush();
        assert!(fine.try_recv().is_ok_and(|saved| saved.is_ok()));
    }
}
