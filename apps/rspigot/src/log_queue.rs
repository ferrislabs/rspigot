use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use tracing_subscriber::fmt::MakeWriter;

pub const QUEUE_CAPACITY: usize = 16_384;
pub const FLUSH_TIMEOUT: Duration = Duration::from_secs(5);
const WRITER_THREAD: &str = "Log writer";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Console,
    File,
}

#[derive(Default)]
struct Dropped {
    console: AtomicU64,
    file: AtomicU64,
}

impl Dropped {
    fn of(&self, target: Target) -> &AtomicU64 {
        match target {
            Target::Console => &self.console,
            Target::File => &self.file,
        }
    }
}

enum Command {
    Line(Target, Vec<u8>),
    Flush(Sender<()>),
}

#[derive(Clone)]
pub struct LogQueue {
    sender: Sender<Command>,
    dropped: Arc<Dropped>,
}

#[derive(Clone)]
pub struct QueueWriter {
    queue: LogQueue,
    target: Target,
}

impl LogQueue {
    pub fn spawn<C, F>(console: C, file: Option<F>, capacity: usize) -> Self
    where
        C: Write + Send + 'static,
        F: Write + Send + 'static,
    {
        let (sender, receiver) = bounded(capacity);
        let dropped = Arc::new(Dropped::default());
        let counter = Arc::clone(&dropped);
        let spawned = thread::Builder::new()
            .name(WRITER_THREAD.to_owned())
            .spawn(move || drain(&receiver, &counter, console, file));
        if let Err(error) = spawned {
            eprintln!("could not start the log writer: {error}");
        }
        Self { sender, dropped }
    }

    pub fn console(&self) -> QueueWriter {
        QueueWriter {
            queue: self.clone(),
            target: Target::Console,
        }
    }

    pub fn file(&self) -> QueueWriter {
        QueueWriter {
            queue: self.clone(),
            target: Target::File,
        }
    }

    pub fn flush(&self, timeout: Duration) -> bool {
        let (ack, acked) = bounded(1);
        if self
            .sender
            .send_timeout(Command::Flush(ack), timeout)
            .is_err()
        {
            return false;
        }
        acked.recv_timeout(timeout).is_ok()
    }
}

impl Write for QueueWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self
            .queue
            .sender
            .try_send(Command::Line(self.target, buf.to_vec()))
        {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.queue
                    .dropped
                    .of(self.target)
                    .fetch_add(1, Ordering::Relaxed);
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for QueueWriter {
    type Writer = QueueWriter;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn dropped_line(target: Target, count: u64) -> Vec<u8> {
    let now = chrono::Local::now().format("%H:%M:%S");
    let text = match target {
        Target::Console => {
            format!("[{now} WARN]: {count} log lines were dropped because the log queue was full\n")
        }
        Target::File => format!(
            "[{now}] [{WRITER_THREAD}/WARN]: {count} log lines were dropped because the log queue was full\n"
        ),
    };
    text.into_bytes()
}

fn drain<C: Write, F: Write>(
    receiver: &Receiver<Command>,
    dropped: &Dropped,
    mut console: C,
    mut file: Option<F>,
) {
    for command in receiver {
        let missed = dropped.console.swap(0, Ordering::Relaxed);
        if missed > 0 {
            let _ = console.write_all(&dropped_line(Target::Console, missed));
        }
        let missed = dropped.file.swap(0, Ordering::Relaxed);
        if let Some(file) = file.as_mut().filter(|_| missed > 0) {
            let _ = file.write_all(&dropped_line(Target::File, missed));
        }
        match command {
            Command::Line(Target::Console, bytes) => {
                let _ = console.write_all(&bytes);
            }
            Command::Line(Target::File, bytes) => {
                if let Some(file) = file.as_mut() {
                    let _ = file.write_all(&bytes);
                }
            }
            Command::Flush(ack) => {
                let _ = console.flush();
                if let Some(file) = file.as_mut() {
                    let _ = file.flush();
                }
                let _ = ack.send(());
            }
        }
    }
}

static INSTALLED: OnceLock<LogQueue> = OnceLock::new();

pub fn install(queue: &LogQueue) {
    let _ = INSTALLED.set(queue.clone());
}

pub fn flush_installed() {
    if let Some(queue) = INSTALLED.get() {
        queue.flush(FLUSH_TIMEOUT);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use super::*;

    #[derive(Clone, Default)]
    struct Memory(Arc<Mutex<Vec<u8>>>);

    impl Memory {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl Write for Memory {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct Gated {
        gate: Receiver<()>,
        inner: Memory,
    }

    impl Write for Gated {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let _ = self.gate.recv();
            self.inner.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn lines_of(text: &str) -> Vec<&str> {
        text.lines().filter(|l| l.starts_with("line ")).collect()
    }

    #[test]
    fn a_burst_returns_while_the_sink_is_blocked() {
        let (hold, gate) = bounded::<()>(0);
        let inner = Memory::default();
        let queue = LogQueue::spawn(
            Gated {
                gate,
                inner: inner.clone(),
            },
            None::<Memory>,
            4,
        );
        let mut writer = queue.console();
        let started = Instant::now();
        for n in 0..10_000 {
            writer.write_all(format!("line {n}\n").as_bytes()).unwrap();
        }
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(hold);
        assert!(queue.flush(Duration::from_secs(5)));
        assert!(inner.text().contains("log lines were dropped"));
    }

    #[test]
    fn every_line_arrives_in_order_in_both_outputs() {
        let console = Memory::default();
        let file = Memory::default();
        let queue = LogQueue::spawn(console.clone(), Some(file.clone()), 1_000);
        let mut to_console = queue.console();
        let mut to_file = queue.file();
        for n in 0..500 {
            to_console
                .write_all(format!("line {n}\n").as_bytes())
                .unwrap();
            to_file.write_all(format!("line {n}\n").as_bytes()).unwrap();
        }
        assert!(queue.flush(Duration::from_secs(5)));
        let expected: Vec<String> = (0..500).map(|n| format!("line {n}")).collect();
        assert_eq!(lines_of(&console.text()), expected);
        assert_eq!(lines_of(&file.text()), expected);
        assert!(!console.text().contains("dropped"));
    }

    #[test]
    fn overflow_drops_lines_then_reports_how_many() {
        let (hold, gate) = bounded::<()>(0);
        let inner = Memory::default();
        let queue = LogQueue::spawn(
            Gated {
                gate,
                inner: inner.clone(),
            },
            None::<Memory>,
            2,
        );
        let mut writer = queue.console();
        for n in 0..10 {
            writer.write_all(format!("line {n}\n").as_bytes()).unwrap();
        }
        drop(hold);
        assert!(queue.flush(Duration::from_secs(5)));
        let text = inner.text();
        let delivered = lines_of(&text).len() as u64;
        let notices: Vec<&str> = text.lines().filter(|l| l.contains("dropped")).collect();
        assert_eq!(notices.len(), 1, "{text}");
        let reported: u64 = notices[0]
            .split_whitespace()
            .find_map(|word| word.parse().ok())
            .unwrap();
        assert!(reported >= 7);
        assert_eq!(delivered + reported, 10);
    }

    fn reported_by(text: &str) -> u64 {
        text.lines()
            .filter(|line| line.contains("dropped"))
            .filter_map(|line| {
                line.split_whitespace()
                    .find_map(|word| word.parse::<u64>().ok())
            })
            .sum()
    }

    #[test]
    fn each_output_reports_only_the_lines_it_lost() {
        let (hold, gate) = bounded::<()>(0);
        let console = Memory::default();
        let file = Memory::default();
        let queue = LogQueue::spawn(
            Gated {
                gate,
                inner: console.clone(),
            },
            Some(file.clone()),
            2,
        );
        let mut to_console = queue.console();
        let mut to_file = queue.file();
        for n in 0..10 {
            to_console
                .write_all(format!("line {n}\n").as_bytes())
                .unwrap();
        }
        to_file.write_all(b"line of the file\n").unwrap();
        drop(hold);
        assert!(queue.flush(Duration::from_secs(5)));
        let kept = |text: &str| text.lines().filter(|line| line.starts_with("line")).count() as u64;
        let console = console.text();
        let file = file.text();
        assert_eq!(kept(&console) + reported_by(&console), 10, "{console}");
        assert_eq!(kept(&file) + reported_by(&file), 1, "{file}");
    }

    #[test]
    fn flush_writes_everything_still_queued() {
        let (hold, gate) = bounded::<()>(0);
        let inner = Memory::default();
        let queue = LogQueue::spawn(
            Gated {
                gate,
                inner: inner.clone(),
            },
            None::<Memory>,
            100,
        );
        let mut writer = queue.console();
        for n in 0..50 {
            writer.write_all(format!("line {n}\n").as_bytes()).unwrap();
        }
        drop(hold);
        assert!(queue.flush(Duration::from_secs(5)));
        assert_eq!(lines_of(&inner.text()).len(), 50);
    }

    #[test]
    fn flush_gives_up_when_the_sink_never_answers() {
        let (hold, gate) = bounded::<()>(0);
        let queue = LogQueue::spawn(
            Gated {
                gate,
                inner: Memory::default(),
            },
            None::<Memory>,
            1,
        );
        let mut writer = queue.console();
        writer.write_all(b"line 0\n").unwrap();
        writer.write_all(b"line 1\n").unwrap();
        assert!(!queue.flush(Duration::from_millis(100)));
        drop(hold);
    }
}
