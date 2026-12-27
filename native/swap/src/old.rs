//! The program that flies: it is asked to swap, and hands its flight over.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use app::native::{Handover, Sim};

use crate::{ARGUMENT, About, Told};

/// How often the new program is told where the flight is.
const TELL: Duration = Duration::from_secs(1);
/// The most that the new one may take to load, and to draw once it has the
/// flight.
const LOADS: Duration = Duration::from_secs(180);
const DRAWS: Duration = Duration::from_secs(10);
/// How long the flight has to be quiet, and the longest wait for that.
const QUIET: Duration = Duration::from_secs(1);
const WAITS: Duration = Duration::from_secs(60);
/// How long the flight stands after a swap that failed.
const STANDS: Duration = Duration::from_millis(1500);
/// How many times a new program is started for one swap: the player may
/// change the aircraft while it loads.
const STARTS: u32 = 4;

/// What the program does after a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Fly,
    /// The new program flies: this one ends, with no word to the player.
    Gone,
}

/// Who asked: told each step on its connection.
type Asker = UnixStream;

struct Started {
    child: Child,
    tell: Sender<String>,
    said: Receiver<String>,
}

struct Swap {
    program: PathBuf,
    asker: Asker,
    starts: u32,
    phase: Phase,
}

enum Phase {
    /// The new program is being started, off the frame's thread.
    Starts(Receiver<Result<Started, String>>),
    Loads { new: Started, first: Handover, since: Instant, told: Option<Instant> },
    /// Loaded: `quiet` is since when the flight has been.
    Waits { new: Started, first: Handover, since: Instant, told: Instant, quiet: Option<Instant> },
    /// The flight is held for the new one.
    Held { new: Started, since: Instant },
    /// The new one failed with the flight held, which stands a moment more.
    Back { until: Instant },
}

pub struct Old {
    asked: Receiver<(PathBuf, Asker)>,
    path: PathBuf,
    arguments: Vec<OsString>,
    swap: Option<Swap>,
    /// The new program, once it has the flight: its pipe tells it when this
    /// one has ended.
    gone: Option<Started>,
}

/// Takes the lines of a new program's output, and writes it what it is told.
fn start(program: &Path, arguments: &[OsString]) -> Result<Started, String> {
    let mut child = Command::new(program)
        .args(arguments)
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    let (mut input, output) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
    let (tell, told) = mpsc::channel::<String>();
    let (say, said) = mpsc::channel();
    std::thread::spawn(move || {
        for line in told {
            if input.write_all(line.as_bytes()).and_then(|()| input.flush()).is_err() {
                break;
            }
        }
    });
    std::thread::spawn(move || BufReader::new(output).lines().map_while(Result::ok).try_for_each(|line| say.send(line)));
    Ok(Started { child, tell, said })
}

impl Started {
    fn tell(&self, word: &str, sim: &Sim, about: &About) -> Handover {
        let flight = sim.hand_over();
        let told = Told { flight, about: about.clone() };
        let json = serde_json::to_string(&told).unwrap_or_default();
        let _ = self.tell.send(format!("{word} {json}\n"));
        told.flight
    }

    /// Ends it, and waits for its end off the frame's thread.
    fn end(self) {
        let mut child = self.child;
        let _ = child.kill();
        std::thread::spawn(move || child.wait());
    }
}

impl Old {
    /// Waits to be asked on the socket at `path`, which only this user can
    /// open. A new program gets `arguments` as well as its own.
    pub fn listen(path: &Path, arguments: Vec<OsString>) -> std::io::Result<Old> {
        let _ = std::fs::remove_file(path);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Bound under a name of its own until its mode is set.
        let bound = path.with_extension(format!("{}", std::process::id()));
        let _ = std::fs::remove_file(&bound);
        let listener = UnixListener::bind(&bound)?;
        std::fs::set_permissions(&bound, std::fs::Permissions::from_mode(0o600))?;
        std::fs::rename(&bound, path)?;
        let (ask, asked) = mpsc::channel();
        std::thread::Builder::new().name("swap".into()).spawn(move || {
            for asker in listener.incoming().map_while(Result::ok) {
                let _ = asker.set_read_timeout(Some(Duration::from_secs(5)));
                let mut line = String::new();
                let read = asker.try_clone().and_then(|from| BufReader::new(from).read_line(&mut line));
                if read.is_ok() && !line.trim().is_empty() && ask.send((PathBuf::from(line.trim()), asker)).is_err() {
                    break;
                }
            }
        })?;
        let arguments = arguments.into_iter().filter(|a| a != ARGUMENT).collect();
        Ok(Old { asked, path: path.to_path_buf(), arguments, swap: None, gone: None })
    }

    fn started(&self, program: &Path) -> Phase {
        let (send, receive) = mpsc::channel();
        let (program, arguments) = (program.to_path_buf(), self.arguments.clone());
        std::thread::spawn(move || send.send(start(&program, &arguments)));
        Phase::Starts(receive)
    }

    /// After a frame: the swap a step on, if one is asked for. `log` takes
    /// what the log should have.
    pub fn frame(&mut self, sim: &mut Sim, about: impl Fn(&Sim) -> About, log: impl Fn(&str)) -> Step {
        // The one check of a frame with no swap.
        if self.swap.is_none() {
            let Ok((program, asker)) = self.asked.try_recv() else { return Step::Fly };
            log(&format!("swap: asked for {}", program.display()));
            let phase = self.started(&program);
            self.swap = Some(Swap { program, asker, starts: 1, phase });
        }
        let Some(Swap { program, mut asker, mut starts, phase }) = self.swap.take() else { return Step::Fly };
        let mut say = |text: &str| {
            log(&format!("swap: {text}"));
            let _ = writeln!(asker, "{text}");
        };
        let now = Instant::now();
        let next = match phase {
            Phase::Starts(started) => match started.try_recv() {
                Ok(Ok(new)) => Ok(Phase::Loads { new, first: Handover::default(), since: now, told: None }),
                Ok(Err(why)) => Err((None, why)),
                Err(TryRecvError::Empty) => Ok(Phase::Starts(started)),
                Err(TryRecvError::Disconnected) => Err((None, "the new program was not started".into())),
            },
            Phase::Loads { new, mut first, since, mut told } => {
                if sim.may_hand_over() && told.is_none_or(|at| now - at >= TELL) {
                    let flight = new.tell("fly", sim, &about(sim));
                    if told.is_none() {
                        first = flight;
                    } else if !first.leads_to(&flight) {
                        return self.again(Swap { program, asker, starts, phase: Phase::Back { until: now } }, new, sim, &log);
                    }
                    told = Some(now);
                }
                match new.said.try_recv() {
                    Ok(line) if line == "ready" => {
                        say(&format!("ready after {:.1} s", since.elapsed().as_secs_f64()));
                        sim.say(Some("NEW VERSION"));
                        Ok(Phase::Waits { new, first, since: now, told: told.unwrap_or(now), quiet: None })
                    }
                    Ok(line) => match line.strip_prefix("failed ") {
                        Some(why) => Err((Some(new), why.to_string())),
                        None => {
                            if line.starts_with("plain ") {
                                say(&line);
                            }
                            Ok(Phase::Loads { new, first, since, told })
                        }
                    },
                    Err(TryRecvError::Disconnected) => Err((Some(new), "the new program ended as it loaded".into())),
                    Err(TryRecvError::Empty) if now - since > LOADS => Err((Some(new), "the new program did not load in time".into())),
                    Err(TryRecvError::Empty) => Ok(Phase::Loads { new, first, since, told }),
                }
            }
            Phase::Waits { new, first, since, mut told, quiet } => {
                let quiet = if sim.quiet() { quiet.or(Some(now)) } else { None };
                if new.said.try_recv() == Err(TryRecvError::Disconnected) {
                    Err((Some(new), "the new program ended as it waited".into()))
                } else if sim.may_hand_over() && (quiet.is_some_and(|q| now - q >= QUIET) || now - since >= WAITS) {
                    sim.hold(true);
                    let flight = new.tell("take", sim, &about(sim));
                    if first.leads_to(&flight) {
                        Ok(Phase::Held { new, since: now })
                    } else {
                        sim.hold(false);
                        return self.again(Swap { program, asker, starts, phase: Phase::Back { until: now } }, new, sim, &log);
                    }
                } else {
                    if sim.may_hand_over() && now - told >= TELL {
                        let flight = new.tell("fly", sim, &about(sim));
                        if !first.leads_to(&flight) {
                            return self.again(Swap { program, asker, starts, phase: Phase::Back { until: now } }, new, sim, &log);
                        }
                        told = now;
                    }
                    Ok(Phase::Waits { new, first, since, told, quiet })
                }
            }
            Phase::Held { new, since } => match new.said.try_recv() {
                Ok(line) if line == "drawn" => {
                    say(&format!("swapped in {:.2} s", since.elapsed().as_secs_f64()));
                    let _ = std::fs::remove_file(&self.path);
                    self.gone = Some(new);
                    return Step::Gone;
                }
                Ok(line) => match line.strip_prefix("failed ") {
                    Some(why) => Err((Some(new), why.to_string())),
                    None => Ok(Phase::Held { new, since }),
                },
                Err(TryRecvError::Disconnected) => Err((Some(new), "the new program ended before it drew".into())),
                Err(TryRecvError::Empty) if now - since > DRAWS => Err((Some(new), "the new program did not draw in time".into())),
                Err(TryRecvError::Empty) => Ok(Phase::Held { new, since }),
            },
            Phase::Back { until } if now < until => Ok(Phase::Back { until }),
            Phase::Back { .. } => {
                sim.hold(false);
                return Step::Fly;
            }
        };
        let phase = match next {
            Ok(phase) => phase,
            Err((new, why)) => {
                say(&format!("failed: {why}"));
                sim.say(None);
                if let Some(new) = new {
                    new.end();
                }
                starts = STARTS;
                Phase::Back { until: now + if sim.held() { STANDS } else { Duration::ZERO } }
            }
        };
        self.swap = Some(Swap { program, asker, starts, phase });
        Step::Fly
    }

    /// The player flies something else than what the new program loads: it is
    /// started afresh.
    fn again(&mut self, swap: Swap, new: Started, sim: &mut Sim, log: &impl Fn(&str)) -> Step {
        new.end();
        sim.say(None);
        let Swap { program, mut asker, starts, phase } = swap;
        let (phase, said) = match starts < STARTS {
            true => (self.started(&program), "started again: the flight is another"),
            false => (phase, "failed: the flight changed too often"),
        };
        log(&format!("swap: {said}"));
        let _ = writeln!(asker, "{said}");
        self.swap = Some(Swap { program, asker, starts: starts + 1, phase });
        Step::Fly
    }
}

impl Drop for Old {
    fn drop(&mut self) {
        if self.gone.is_none() {
            let _ = std::fs::remove_file(&self.path);
        }
        if let Some(Swap { phase: Phase::Loads { new, .. } | Phase::Waits { new, .. } | Phase::Held { new, .. }, .. }) = self.swap.take() {
            new.end();
        }
    }
}
