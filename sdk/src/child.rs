// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Commands the plugin talks with while they run (WIT process.spawn), and their fake: a script the test gives
//! ([`FakeHost::on_spawn`]), run beside the plugin, with no process.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use wit_bindgen::rt::async_support::{FutureReader, StreamReader, StreamResult, StreamWriter};

use super::process::{ExitStatus, Output, RunOptions, SpawnOptions, StreamError};
use crate::bindings::daemon::gasho::plugin::process as wit;
use crate::bindings::daemon::wit_stream;
use crate::error::ExecError;
use crate::tasks::Stop;
use crate::testing::{FakeHost, current};
use crate::time::{sleep, with_timeout};

type Pending<T> = Pin<Box<dyn Future<Output = T>>>;

/// What is kept of a stream when nothing else is said, as process.run has it.
const MAX_OUTPUT: usize = 8 << 20;
const READ: usize = 8 << 10;
/// How many reads of a stream one poll makes at most, so that a command that never stops writing lets others run.
const READS_A_POLL: usize = 32;
/// How long a command's streams are read after it ended: what it started may hold them open.
const DRAIN: Duration = Duration::from_secs(1);
/// How long process.run waits for a command when nothing else is said.
const RUN_TIMEOUT: Duration = Duration::from_secs(30);
/// After SIGTERM, the host sends SIGKILL 5 s later.
const KILL_AFTER: Duration = Duration::from_secs(5);

/// Starts a command, without a shell, and leaves it running (WIT process.spawn). A [`Child`] that is dropped ends.
pub fn spawn<A: Into<String>>(
    command: &str,
    args: impl IntoIterator<Item = A>,
    options: SpawnOptions,
) -> Result<Child, ExecError> {
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    if let Some(f) = current() {
        let call = SpawnCall {
            command: command.to_owned(),
            args,
            options,
        };
        let child = f.spawn_child(call)?;
        return Ok(Child::new(
            command,
            Sink::Fake(FakeStdin(child.clone())),
            Source::Fake(child.clone(), Stream::Stdout),
            Source::Fake(child.clone(), Stream::Stderr),
            Handle::Fake(child),
        ));
    }
    let child = Rc::new(wit::spawn(command, &args, &options)?);
    let (stdin, data) = wit_stream::new::<u8>();
    let written = child.write_stdin(data);
    Ok(Child::new(
        command,
        Sink::Host(stdin, written),
        Source::Host(child.read_stdout()),
        Source::Host(child.read_stderr()),
        Handle::Host(child),
    ))
}

/// A command the plugin talks with (WIT process.child). It ends when it is dropped.
///
/// - Its stdout and stderr are read whenever the plugin waits for it ([`Child::write`], [`Child::next_line`],
///   [`Child::wait`]), so that neither fills up while the plugin waits for the other
/// - Giving up a wait ([`with_timeout`], [`Stop::unless_stopped`]) loses nothing: the next one goes on where it was
/// - Keep it in an async function: the host stops a part that drops it in an export that is not async (see the crate's
///   documentation)
///
/// ```ignore
/// let mut child = process::spawn("codex", ["app-server"], SpawnOptions::default())?.max_line(1 << 20);
/// child.write(format!("{request}\n")).await?;
/// while let Some(line) = child.next_line().await? { /* … */ }
/// ```
pub struct Child {
    command: String,
    stdin: Stdin,
    stdout: Reader,
    stderr: Reader,
    /// What stdout gave and `next_line` did not give yet: from `given` on.
    out: Vec<u8>,
    given: usize,
    /// How much of what is left has no end of a line in it.
    scanned: usize,
    /// All that stdout gave.
    taken: usize,
    err: Vec<u8>,
    max_line: usize,
    max_stdout: usize,
    max_stderr: usize,
    /// stderr gave more than is kept.
    err_over: bool,
    /// It was stopped for writing more than it may.
    over: Option<Over>,
    exit: Exit,
    /// The last: the host lets go of the command after its streams and what waits for it.
    handle: Handle,
}

#[derive(Clone, Copy)]
enum Over {
    Line,
    Stdout,
}

enum Handle {
    Host(Rc<wit::Child>),
    Fake(FakeChild),
}

impl Handle {
    fn kill(&self) {
        match self {
            Self::Host(c) => c.kill(),
            Self::Fake(c) => c.kill(),
        }
    }

    fn wait(&self) -> Pending<ExitStatus> {
        match self {
            Self::Host(c) => {
                let c = c.clone();
                Box::pin(async move { c.wait().await })
            }
            Self::Fake(c) => {
                let c = c.clone();
                Box::pin(async move { c.until(|p| p.status).await })
            }
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // The host ends the command of a resource that is dropped.
        if let Self::Fake(c) = self {
            c.dropped();
        }
    }
}

enum Exit {
    Unasked,
    Waiting(Pending<ExitStatus>),
    Ended(ExitStatus),
}

impl Child {
    fn new(command: &str, stdin: Sink, stdout: Source, stderr: Source, handle: Handle) -> Self {
        Self {
            command: command.to_owned(),
            stdin: Stdin {
                state: Writing::Idle(stdin),
                waiting: Vec::new(),
                closing: false,
            },
            stdout: Reader::Idle(stdout),
            stderr: Reader::Idle(stderr),
            out: Vec::new(),
            given: 0,
            scanned: 0,
            taken: 0,
            err: Vec::new(),
            max_line: MAX_OUTPUT,
            max_stdout: MAX_OUTPUT,
            max_stderr: MAX_OUTPUT,
            err_over: false,
            over: None,
            exit: Exit::Unasked,
            handle,
        }
    }

    /// The longest line of stdout, in bytes: 8 MB when not set. A longer one stops the command.
    pub fn max_line(mut self, bytes: usize) -> Self {
        self.max_line = bytes;
        self
    }

    /// The most it may write to stdout in all, in bytes: 8 MB when not set. More stops it.
    pub fn max_stdout(mut self, bytes: usize) -> Self {
        self.max_stdout = bytes;
        self
    }

    /// How much of the beginning of stderr is kept, in bytes: 8 MB when not set. The rest is read and left.
    pub fn max_stderr(mut self, bytes: usize) -> Self {
        self.max_stderr = bytes;
        self
    }

    /// Writes `data` to its stdin, and waits until the command has it (or the system's pipe). Given up half way, the
    /// rest still goes, while the plugin waits for the command.
    pub async fn write(&mut self, data: impl AsRef<[u8]>) -> Result<(), StreamError> {
        self.stdin.waiting.extend_from_slice(data.as_ref());
        poll_fn(|cx| {
            self.poll_output(cx);
            self.stdin.poll(cx)
        })
        .await
    }

    /// Closes its stdin, after what was written to it.
    pub fn close_stdin(&mut self) {
        self.stdin.closing = true;
        if self.stdin.waiting.is_empty() && matches!(self.stdin.state, Writing::Idle(_)) {
            self.stdin.state = Writing::Closed(StreamError::Closed);
        }
    }

    /// The next line of its stdout, without its end ("\n" or "\r\n"): the last may have had none, and none comes after
    /// it. What is not UTF-8 is read as U+FFFD.
    ///
    /// An error, from then on, once the command wrote too long a line or too much in all ([`Child::max_line`],
    /// [`Child::max_stdout`]): it is told to end, as [`Child::kill`] does.
    pub async fn next_line(&mut self) -> Result<Option<String>, ExecError> {
        poll_fn(|cx| {
            let _ = self.stdin.poll(cx);
            self.poll_output(cx);
            if let Some(line) = self.take_line() {
                return Poll::Ready(Ok(Some(line)));
            }
            if self.over.is_none() && self.out.len() - self.given > self.max_line {
                self.stop_for(Over::Line);
            }
            if let Some(over) = self.over {
                return Poll::Ready(Err(self.over_error(over)));
            }
            if !matches!(self.stdout, Reader::Ended) {
                return Poll::Pending;
            }
            let rest = self.out.split_off(self.given);
            (self.given, self.scanned) = (self.out.len(), 0);
            Poll::Ready(Ok((!rest.is_empty()).then(|| text_of(&rest))))
        })
        .await
    }

    /// Closes its stdin and waits for it to end, with what it still writes: the lines that are left are there for
    /// [`Child::next_line`]. What it started may hold its stdout and stderr open: they are read for 1 s more, no longer.
    pub async fn wait(&mut self) -> ExitStatus {
        self.close_stdin();
        let status = poll_fn(|cx| self.poll_exit(cx)).await;
        let _ = with_timeout(DRAIN, poll_fn(|cx| self.poll_closed(cx))).await;
        status
    }

    /// Tells it to end: SIGTERM to its process group, then SIGKILL 5 s later. [`Child::wait`] waits for that.
    pub fn kill(&self) {
        self.handle.kill();
    }

    /// What it wrote to stderr so far: the beginning of it ([`Child::max_stderr`]). All of it is there after
    /// [`Child::wait`].
    pub fn stderr(&self) -> String {
        text_of(&self.err)
    }

    fn stop_for(&mut self, over: Over) {
        self.over = Some(over);
        self.kill();
    }

    fn over_error(&self, over: Over) -> ExecError {
        let command = &self.command;
        ExecError {
            message: match over {
                Over::Line => format!("{command} の出力の 1 行が {} バイトを超えました。", self.max_line),
                Over::Stdout => format!("{command} の出力が {} バイトを超えました。", self.max_stdout),
            },
            stderr: self.stderr(),
            ..ExecError::killed(command)
        }
    }

    /// Takes the next whole line of what stdout gave.
    fn take_line(&mut self) -> Option<String> {
        let left = &self.out[self.given..];
        let Some(n) = left[self.scanned..].iter().position(|b| *b == b'\n') else {
            self.scanned = left.len();
            return None;
        };
        let end = self.scanned + n;
        if end > self.max_line {
            // Left there: next_line says so.
            return None;
        }
        let line = &left[..end];
        let line = text_of(line.strip_suffix(b"\r").unwrap_or(line));
        self.given += end + 1;
        self.scanned = 0;
        // What was given goes once it is most of it, so that many short lines do not move the rest each time.
        if self.given > self.out.len() / 2 {
            self.out.drain(..self.given);
            self.given = 0;
        }
        Some(line)
    }

    /// Takes what its stdout and stderr have now, and wakes `cx` when there is more.
    fn poll_output(&mut self, cx: &mut Context<'_>) {
        for n in 0.. {
            if n == READS_A_POLL {
                cx.waker().wake_by_ref();
                break;
            }
            let Poll::Ready(Some(data)) = self.stderr.poll(cx) else {
                break;
            };
            let room = self.max_stderr.saturating_sub(self.err.len()).min(data.len());
            self.err.extend_from_slice(&data[..room]);
            self.err_over |= room < data.len();
        }
        for n in 0.. {
            if n == READS_A_POLL {
                cx.waker().wake_by_ref();
                break;
            }
            let Poll::Ready(Some(data)) = self.stdout.poll(cx) else {
                break;
            };
            let room = self.max_stdout.saturating_sub(self.taken).min(data.len());
            self.taken += data.len();
            self.out.extend_from_slice(&data[..room]);
            if room < data.len() && self.over.is_none() {
                self.stop_for(Over::Stdout);
            }
        }
    }

    fn poll_exit(&mut self, cx: &mut Context<'_>) -> Poll<ExitStatus> {
        let _ = self.stdin.poll(cx);
        self.poll_output(cx);
        loop {
            match &mut self.exit {
                Exit::Unasked => self.exit = Exit::Waiting(self.handle.wait()),
                Exit::Waiting(w) => match w.as_mut().poll(cx) {
                    Poll::Ready(status) => self.exit = Exit::Ended(status),
                    Poll::Pending => return Poll::Pending,
                },
                Exit::Ended(status) => return Poll::Ready(*status),
            }
        }
    }

    /// Ready once its stdout and stderr have ended.
    fn poll_closed(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        self.poll_output(cx);
        if matches!((&self.stdout, &self.stderr), (Reader::Ended, Reader::Ended)) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Runs a command to its end, as [`run`](super::process::run) does and with its options, and keeps what it wrote when it
/// is stopped, for taking too long or by `stop`: the error's stdout and stderr have it, up to `max_output` each. A
/// command that is stopped has 5 s to end by itself, and what it writes then is kept too.
pub async fn collect<A: Into<String>>(
    command: &str,
    args: impl IntoIterator<Item = A>,
    options: RunOptions,
    stop: &Stop,
) -> Result<Output, ExecError> {
    let stopped = || format!("{command} を止めました。");
    if stop.is_stopped() {
        return Err(ExecError {
            message: stopped(),
            ..ExecError::killed(command)
        });
    }
    let max = options.max_output.map_or(MAX_OUTPUT, |m| m as usize);
    let limit = options
        .timeout_ms
        .map_or(RUN_TIMEOUT, |t| Duration::from_millis(u64::from(t)));
    let spawned = SpawnOptions {
        cwd: options.cwd,
        env: options.env,
    };
    let mut child = spawn(command, args, spawned)?.max_stdout(max).max_stderr(max);
    child.stdin.waiting = options.stdin.unwrap_or_default();
    child.close_stdin();

    let too_much = || format!("{command} の出力が {max} バイトを超えました。");
    let ended = with_timeout(limit, stop.unless_stopped(child.ended_or_over())).await;
    let (status, why) = match ended {
        Ok(Some(Some(status))) => (Some(status), None),
        Ok(Some(None)) => (None, Some(too_much())),
        Ok(None) => (None, Some(stopped())),
        Err(_) => (
            None,
            Some(format!(
                "{command} が {} ms のうちに終わりませんでした。",
                limit.as_millis()
            )),
        ),
    };
    if why.is_some() {
        child.kill();
        let _ = with_timeout(KILL_AFTER + DRAIN, child.wait()).await;
    }
    let (stdout, stderr) = (text_of(&child.out), child.stderr());
    match (status, why) {
        (Some(s), None) if s.success() => Ok(Output { stdout, stderr }),
        (status, why) => {
            let code = status.and_then(|s| s.code);
            Err(ExecError {
                message: why.unwrap_or_else(|| match (code, status.and_then(|s| s.signal)) {
                    (Some(code), _) => format!("{command} が失敗しました（終了コード {code}）。"),
                    (None, Some(signal)) => format!("{command} が失敗しました（シグナル {signal}）。"),
                    (None, None) => format!("{command} が失敗しました。"),
                }),
                exit_code: code,
                stdout,
                stderr,
                killed: code.is_none(),
                ..ExecError::killed(command)
            })
        }
    }
}

impl Child {
    /// Waits for it to end, with all it writes; none as soon as it writes more than is kept.
    async fn ended_or_over(&mut self) -> Option<ExitStatus> {
        let over = |c: &Self| c.over.is_some() || c.err_over;
        let status = poll_fn(|cx| {
            let exit = self.poll_exit(cx);
            if over(self) { Poll::Ready(None) } else { exit.map(Some) }
        })
        .await?;
        let _ = with_timeout(DRAIN, poll_fn(|cx| self.poll_closed(cx))).await;
        (!over(self)).then_some(status)
    }
}

// ---- its streams ----

/// Where its stdin is written. A write under way is kept across the plugin's waits, as a read is ([`Reader`]).
struct Stdin {
    state: Writing,
    /// What is still to be written.
    waiting: Vec<u8>,
    /// Closed once all is written.
    closing: bool,
}

enum Writing {
    Idle(Sink),
    Busy(Pending<Result<Sink, StreamError>>),
    Closed(StreamError),
}

enum Sink {
    Host(StreamWriter<u8>, FutureReader<Result<(), StreamError>>),
    Fake(FakeStdin),
}

/// The plugin's end of a fake command's stdin: dropped, it is closed.
struct FakeStdin(FakeChild);

impl Drop for FakeStdin {
    fn drop(&mut self) {
        self.0.stdin_closed();
    }
}

impl Stdin {
    /// Ready once all is written.
    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), StreamError>> {
        loop {
            match std::mem::replace(&mut self.state, Writing::Closed(StreamError::Closed)) {
                Writing::Idle(sink) if !self.waiting.is_empty() => {
                    self.state = Writing::Busy(Box::pin(sink.write(std::mem::take(&mut self.waiting))));
                }
                Writing::Idle(sink) => {
                    if !self.closing {
                        self.state = Writing::Idle(sink);
                    }
                    return Poll::Ready(Ok(()));
                }
                Writing::Busy(mut write) => match write.as_mut().poll(cx) {
                    Poll::Pending => {
                        self.state = Writing::Busy(write);
                        return Poll::Pending;
                    }
                    Poll::Ready(Ok(sink)) => self.state = Writing::Idle(sink),
                    Poll::Ready(Err(e)) => self.state = Writing::Closed(e),
                },
                Writing::Closed(e) => {
                    self.state = Writing::Closed(e);
                    self.waiting.clear();
                    return Poll::Ready(Err(e));
                }
            }
        }
    }
}

impl Sink {
    /// Writes all of `data`: the sink again, for the next.
    async fn write(self, data: Vec<u8>) -> Result<Self, StreamError> {
        match self {
            Self::Host(mut stdin, written) => {
                if stdin.write_all(data).await.is_empty() {
                    return Ok(Self::Host(stdin, written));
                }
                drop(stdin);
                Err(written.await.err().unwrap_or(StreamError::Closed))
            }
            Self::Fake(stdin) => {
                stdin.0.take_stdin(data).await?;
                Ok(Self::Fake(stdin))
            }
        }
    }
}

/// A stream it writes. A read under way is kept across the plugin's waits: one that is dropped would lose what it was
/// about to give.
enum Reader {
    Idle(Source),
    Busy(Pending<(Source, Option<Vec<u8>>)>),
    Ended,
}

enum Source {
    Host(StreamReader<u8>),
    Fake(FakeChild, Stream),
}

impl Reader {
    /// What came next; none at its end.
    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Option<Vec<u8>>> {
        loop {
            match std::mem::replace(self, Self::Ended) {
                Self::Ended => return Poll::Ready(None),
                Self::Idle(source) => *self = Self::Busy(Box::pin(source.read())),
                Self::Busy(mut read) => match read.as_mut().poll(cx) {
                    Poll::Pending => {
                        *self = Self::Busy(read);
                        return Poll::Pending;
                    }
                    Poll::Ready((source, data)) => {
                        if data.is_some() {
                            *self = Self::Idle(source);
                        }
                        return Poll::Ready(data);
                    }
                },
            }
        }
    }
}

impl Source {
    async fn read(self) -> (Self, Option<Vec<u8>>) {
        match self {
            Self::Host(mut stream) => loop {
                let (result, data) = stream.read(Vec::with_capacity(READ)).await;
                if !data.is_empty() {
                    return (Self::Host(stream), Some(data));
                }
                if !matches!(result, StreamResult::Complete(_)) {
                    return (Self::Host(stream), None);
                }
            },
            Self::Fake(child, of) => {
                let data = child.give(of).await;
                (Self::Fake(child, of), data)
            }
        }
    }
}

// ---- the fake ----

/// How much a pipe holds, as Linux has it: a side that writes more waits for the other to read.
const PIPE: usize = 64 << 10;

/// A command the plugin started ([`spawn`]), as the fake host keeps it ([`FakeHost::spawns`]).
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnCall {
    pub command: String,
    pub args: Vec<String>,
    pub options: SpawnOptions,
}

/// What a fake command does, to its exit code.
pub type Script = Pin<Box<dyn Future<Output = i32>>>;

/// A fake command. Its script is on its side of the streams ([`FakeChild::read_line`], [`FakeChild::println`], …), and
/// the test sees what became of it ([`FakeChild::stdin`], [`FakeChild::is_killed`], …; [`FakeHost::children`]). Clones
/// are the same one.
///
/// It ends with its script, and at once when the plugin kills it, unless it traps that ([`FakeChild::trap_term`]).
#[derive(Clone)]
pub struct FakeChild(Rc<RefCell<Process>>);

#[derive(Clone, Copy)]
enum Stream {
    Stdout,
    Stderr,
}

#[derive(Default)]
struct Pipe {
    data: VecDeque<u8>,
    ended: bool,
}

#[derive(Default)]
struct Process {
    stdin: Pipe,
    stdout: Pipe,
    stderr: Pipe,
    /// All the plugin wrote.
    written: Vec<u8>,
    traps_term: bool,
    killed: bool,
    dropped: bool,
    status: Option<ExitStatus>,
    waiting: Vec<Waker>,
}

impl Process {
    fn stream(&mut self, of: Stream) -> &mut Pipe {
        match of {
            Stream::Stdout => &mut self.stdout,
            Stream::Stderr => &mut self.stderr,
        }
    }

    fn end(&mut self, code: Option<i32>, signal: Option<i32>) {
        if self.status.is_none() {
            self.status = Some(ExitStatus { code, signal });
            self.stdin.ended = true;
            self.stdout.ended = true;
            self.stderr.ended = true;
        }
    }
}

impl FakeChild {
    fn new() -> Self {
        Self(Rc::default())
    }

    /// Changes it, and wakes all that wait for it.
    fn change<T>(&self, f: impl FnOnce(&mut Process) -> T) -> T {
        let (out, waiting) = {
            let mut p = self.0.borrow_mut();
            (f(&mut p), std::mem::take(&mut p.waiting))
        };
        waiting.iter().for_each(Waker::wake_by_ref);
        out
    }

    /// Waits until `f` gives something, which it may take out of it.
    async fn until<T>(&self, mut f: impl FnMut(&mut Process) -> Option<T>) -> T {
        poll_fn(|cx| {
            let found = f(&mut self.0.borrow_mut());
            match found {
                Some(out) => {
                    self.change(|_| ());
                    Poll::Ready(out)
                }
                None => {
                    self.wake_on_change(cx);
                    Poll::Pending
                }
            }
        })
        .await
    }

    fn wake_on_change(&self, cx: &Context<'_>) {
        let waiting = &mut self.0.borrow_mut().waiting;
        if !waiting.iter().any(|w| w.will_wake(cx.waker())) {
            waiting.push(cx.waker().clone());
        }
    }

    // The script's side.

    async fn put(&self, of: Stream, data: &[u8]) {
        let mut left = data;
        while !left.is_empty() {
            let n = self
                .until(|p| {
                    let pipe = p.stream(of);
                    let n = PIPE.saturating_sub(pipe.data.len()).min(left.len());
                    pipe.data.extend(&left[..n]);
                    (n > 0).then_some(n)
                })
                .await;
            left = &left[n..];
        }
    }

    /// Writes to its stdout: waits while the pipe is full (64 KB) and the plugin does not read.
    pub async fn print(&self, data: impl AsRef<[u8]>) {
        self.put(Stream::Stdout, data.as_ref()).await;
    }

    /// Writes a line to its stdout.
    pub async fn println(&self, line: impl AsRef<[u8]>) {
        self.put(Stream::Stdout, &[line.as_ref(), b"\n"].concat()).await;
    }

    /// Writes to its stderr.
    pub async fn eprint(&self, data: impl AsRef<[u8]>) {
        self.put(Stream::Stderr, data.as_ref()).await;
    }

    /// The next line of its stdin, without its end; none once the plugin closed it and all is read.
    pub async fn read_line(&self) -> Option<String> {
        let mut line: Vec<u8> = Vec::new();
        loop {
            let (more, ended) = self
                .until(|p| {
                    let data = &mut p.stdin.data;
                    if let Some(n) = data.iter().position(|b| *b == b'\n') {
                        return Some((data.drain(..=n).collect::<Vec<u8>>(), true));
                    }
                    // A line may be longer than the pipe.
                    (p.stdin.ended || !data.is_empty()).then(|| (data.drain(..).collect(), p.stdin.ended))
                })
                .await;
            line.extend(more);
            if ended {
                break;
            }
        }
        if line.is_empty() {
            return None;
        }
        Some(text_of(line.strip_suffix(b"\n").unwrap_or(&line)))
    }

    /// All that is left of its stdin, once the plugin closed it.
    pub async fn read_to_end(&self) -> Vec<u8> {
        let mut all = Vec::new();
        while let Some(more) = self
            .until(|p| match p.stdin.data.is_empty() {
                false => Some(Some(p.stdin.data.drain(..).collect::<Vec<u8>>())),
                true => p.stdin.ended.then_some(None),
            })
            .await
        {
            all.extend(more);
        }
        all
    }

    /// Goes on when the plugin kills it, as a command that handles SIGTERM: it ends with its script, or 5 s later.
    pub fn trap_term(&self) {
        self.0.borrow_mut().traps_term = true;
    }

    /// Waits until the plugin kills it: see [`FakeChild::trap_term`].
    pub async fn killed(&self) {
        self.until(|p| p.killed.then_some(())).await;
    }

    // The test's side.

    /// All the plugin wrote to its stdin, read or not.
    pub fn stdin(&self) -> String {
        text_of(&self.0.borrow().written)
    }

    /// The plugin closed its stdin, or it ended.
    pub fn is_stdin_closed(&self) -> bool {
        self.0.borrow().stdin.ended
    }

    /// The plugin told it to end while it ran.
    pub fn is_killed(&self) -> bool {
        self.0.borrow().killed
    }

    /// The plugin dropped it while it ran.
    pub fn is_dropped(&self) -> bool {
        self.0.borrow().dropped
    }

    /// It has not ended.
    pub fn is_running(&self) -> bool {
        self.status().is_none()
    }

    /// How it ended.
    pub fn status(&self) -> Option<ExitStatus> {
        self.0.borrow().status
    }

    // The plugin's side.

    fn kill(&self) {
        self.change(|p| {
            if p.status.is_none() {
                p.killed = true;
                if !p.traps_term {
                    p.end(None, Some(15));
                }
            }
        });
    }

    fn dropped(&self) {
        self.change(|p| {
            if p.status.is_none() {
                p.dropped = true;
                p.end(None, Some(9));
            }
        });
    }

    fn stdin_closed(&self) {
        self.change(|p| p.stdin.ended = true);
    }

    async fn take_stdin(&self, data: Vec<u8>) -> Result<(), StreamError> {
        let mut left = &data[..];
        while !left.is_empty() {
            let n = self
                .until(|p| {
                    if p.status.is_some() {
                        return Some(Err(StreamError::Closed));
                    }
                    let n = PIPE.saturating_sub(p.stdin.data.len()).min(left.len());
                    p.stdin.data.extend(&left[..n]);
                    p.written.extend(&left[..n]);
                    (n > 0).then_some(Ok(n))
                })
                .await?;
            left = &left[n..];
        }
        Ok(())
    }

    async fn give(&self, of: Stream) -> Option<Vec<u8>> {
        self.until(|p| {
            let pipe = p.stream(of);
            let n = pipe.data.len().min(READ);
            match n {
                0 => pipe.ended.then_some(None),
                _ => Some(Some(pipe.data.drain(..n).collect())),
            }
        })
        .await
    }

    /// Runs its script to its end, or to the end of the command.
    async fn run(self, mut script: Script) {
        let mut term: Option<Pending<()>> = None;
        let (code, signal) = poll_fn(|cx| {
            if self.status().is_some() {
                return Poll::Ready((None, None));
            }
            if self.is_killed() {
                let term = term.get_or_insert_with(|| Box::pin(sleep(KILL_AFTER)));
                if term.as_mut().poll(cx).is_ready() {
                    return Poll::Ready((None, Some(9)));
                }
            }
            if let Poll::Ready(code) = script.as_mut().poll(cx) {
                return Poll::Ready((Some(code), None));
            }
            self.wake_on_change(cx);
            Poll::Pending
        })
        .await;
        self.change(|p| p.end(code, signal));
    }
}

type OnSpawn = Box<dyn FnMut(&SpawnCall, FakeChild) -> Result<Script, ExecError>>;

/// What the fake host keeps of the commands the plugin talks with.
#[derive(Default)]
pub(crate) struct Fake {
    calls: Vec<SpawnCall>,
    children: Vec<FakeChild>,
    on: Option<OnSpawn>,
}

impl FakeHost {
    /// What a command the plugin talks with ([`spawn`], [`collect`]) does: `f` is called once a command, after it is
    /// kept ([`FakeHost::spawns`]), and gives its script, which ends with its exit code. Without it, a command is not
    /// found. The script waits with [`crate::time::sleep`], by the test's clock.
    ///
    /// ```
    /// # #[cfg(feature = "daemon")] {
    /// use gasho_plugin::daemon::process::{SpawnOptions, spawn};
    /// use gasho_plugin::testing::{FakeHost, block_on};
    ///
    /// let host = FakeHost::new();
    /// host.on_spawn(|_, child| {
    ///     Ok(Box::pin(async move {
    ///         while let Some(line) = child.read_line().await {
    ///             child.println(format!("{line}, too")).await;
    ///         }
    ///         0
    ///     }))
    /// });
    /// block_on(async {
    ///     let mut child = spawn("cat", ["-u"], SpawnOptions::default()).unwrap();
    ///     child.write("one\n").await.unwrap();
    ///     assert_eq!(child.next_line().await.unwrap().as_deref(), Some("one, too"));
    ///     assert!(child.wait().await.success());
    /// });
    /// assert_eq!(host.children()[0].stdin(), "one\n");
    /// # }
    /// ```
    pub fn on_spawn(&self, f: impl FnMut(&SpawnCall, FakeChild) -> Result<Script, ExecError> + 'static) -> &Self {
        self.0.borrow_mut().spawns.on = Some(Box::new(f));
        self
    }

    /// The commands the plugin started to talk with, in order: those that did not start too.
    pub fn spawns(&self) -> Vec<SpawnCall> {
        self.0.borrow().spawns.calls.clone()
    }

    /// Those that started, in order.
    pub fn children(&self) -> Vec<FakeChild> {
        self.0.borrow().spawns.children.clone()
    }

    fn spawn_child(&self, call: SpawnCall) -> Result<FakeChild, ExecError> {
        self.0.borrow_mut().spawns.calls.push(call.clone());
        // Not borrowed while it answers: it may read the host.
        let on = self.0.borrow_mut().spawns.on.take();
        let Some(mut on) = on else {
            return Err(ExecError::not_found(&call.command));
        };
        let child = FakeChild::new();
        let script = on(&call, child.clone());
        self.0.borrow_mut().spawns.on.get_or_insert(on);
        self.run_beside(child.clone().run(script?));
        self.0.borrow_mut().spawns.children.push(child.clone());
        Ok(child)
    }
}
