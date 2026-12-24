//! Keeps the screen on while a joystick flies.
//!
//! Steam dims the Deck, shows its screen saver and suspends after some
//! minutes without input, and counts only the input that it reads itself.
//! A joystick is read past Steam (`sticks`), so to Steam its pilot is
//! away. While one is in use, this holds the inhibition that the desktop's
//! idle service has for this, `org.freedesktop.ScreenSaver.Inhibit`
//! (https://specifications.freedesktop.org/idle-inhibit/latest). Steam has
//! that service in the Deck's gaming mode, a desktop has its own.
//!
//! The service is asked over the session's D-Bus, in a thread: no frame
//! waits for an answer. The two calls it takes are written here
//! (https://dbus.freedesktop.org/doc/dbus-specification.html).

use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{Receiver, Sender, channel};

use crate::sticks::Stick;

/// How far an axis has to move to be a hand's doing, of its range of 2:
/// more than a sensor wanders at rest, as `input::lever::TAKES`.
const MOVED: f64 = 0.04;
/// How long after its last movement a joystick is in use, ms.
const IN_USE: f64 = 5.0 * 60.0 * 1000.0;

/// Whether the joysticks are in use.
#[derive(Default)]
struct Use {
    /// Each joystick by its number, as it was when last moved.
    at: Vec<(u32, Vec<f64>, Vec<bool>)>,
    moved: Option<f64>,
}

impl Use {
    /// At `now`, ms. One plugged in counts as moved.
    fn see(&mut self, sticks: &[(Stick, u32)], now: f64) -> bool {
        self.at.retain(|(index, ..)| sticks.iter().any(|(_, i)| i == index));
        for (stick, index) in sticks {
            let axes = stick.positions();
            let buttons: Vec<bool> = stick.buttons.iter().map(|&(_, down)| down).collect();
            let same = self.at.iter().any(|(i, a, b)| i == index && *b == buttons && a.iter().zip(&axes).all(|(a, b)| (a - b).abs() < MOVED));
            if !same {
                self.at.retain(|(i, ..)| i != index);
                self.at.push((*index, axes, buttons));
                self.moved = Some(now);
            }
        }
        !sticks.is_empty() && self.moved.is_some_and(|then| now - then < IN_USE)
    }
}

#[derive(Default)]
pub struct Awake {
    used: Use,
    held: bool,
    ask: Option<Sender<bool>>,
}

impl Awake {
    /// Once a frame: holds the inhibition while the joysticks are in use.
    pub fn frame(&mut self, sticks: &[(Stick, u32)], now: f64) {
        let hold = self.used.see(sticks, now);
        if hold != self.held {
            self.held = hold;
            let ask = self.ask.get_or_insert_with(|| {
                let (ask, asked) = channel();
                std::thread::spawn(move || serve(asked));
                ask
            });
            // The thread ends where there is no service; it has said so.
            let _ = ask.send(hold);
        }
    }
}

/// Holds and lets go as asked, on one connection: the service drops the
/// inhibition of a program that is gone.
fn serve(asked: Receiver<bool>) {
    let work = || -> Result<()> {
        let mut bus = Bus::open()?;
        let mut held = None;
        for hold in asked {
            if hold && held.is_none() {
                held = Some(bus.inhibit()?);
                crate::log::line("awake: the screen stays on for the joystick");
            } else if let (false, Some(cookie)) = (hold, held) {
                bus.release(cookie)?;
                held = None;
                crate::log::line("awake: the joystick is at rest, the screen may go off");
            }
        }
        Ok(())
    };
    if let Err(e) = work() {
        crate::log::line(&format!("awake: the screen may go off while a joystick flies: {e}"));
    }
}

const SERVICE: &str = "org.freedesktop.ScreenSaver";
const PATH: &str = "/org/freedesktop/ScreenSaver";

/// A value of the few types used here.
enum Value<'a> {
    Text(&'a str),
    Number(u32),
}

/// A message, little-endian, each value aligned to its own size.
#[derive(Default)]
struct Message(Vec<u8>);

impl Message {
    fn align(&mut self, to: usize) {
        self.0.resize(self.0.len().next_multiple_of(to), 0);
    }

    fn number(&mut self, n: u32) {
        self.align(4);
        self.0.extend(n.to_le_bytes());
    }

    fn text(&mut self, s: &str) {
        self.number(s.len() as u32);
        self.0.extend(s.as_bytes());
        self.0.push(0);
    }

    /// A type's name, whose length is one byte.
    fn signature(&mut self, s: &str) {
        self.0.push(s.len() as u8);
        self.0.extend(s.as_bytes());
        self.0.push(0);
    }

    /// A call of `member` of `service`.
    fn call(serial: u32, service: &str, path: &str, interface: &str, member: &str, args: &[Value]) -> Vec<u8> {
        let mut body = Message::default();
        for arg in args {
            match arg {
                Value::Text(s) => body.text(s),
                Value::Number(n) => body.number(*n),
            }
        }
        let types: String = args.iter().map(|arg| if matches!(arg, Value::Text(_)) { 's' } else { 'u' }).collect();
        // Little-endian, a method call, no flags, version 1.
        let mut m = Message(vec![b'l', 1, 0, 1]);
        m.number(body.0.len() as u32);
        m.number(serial);
        // The header's fields: their length in bytes, then each at 8.
        let start = m.0.len() + 4;
        m.number(0);
        for (code, kind, text) in [(1, "o", path), (2, "s", interface), (3, "s", member), (6, "s", service)] {
            m.align(8);
            m.0.push(code);
            m.signature(kind);
            m.text(text);
        }
        if !types.is_empty() {
            m.align(8);
            m.0.push(8);
            m.signature("g");
            m.signature(&types);
        }
        let length = (m.0.len() - start) as u32;
        m.0[start - 4..start].copy_from_slice(&length.to_le_bytes());
        m.align(8);
        m.0.extend(body.0);
        m.0
    }
}

struct Bus {
    stream: UnixStream,
    serial: u32,
}

fn wrong(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, what.into())
}

impl Bus {
    /// The session's bus.
    fn open() -> Result<Bus> {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").map_err(|_| wrong("no session bus"))?;
        let mut parts = address.split(';').filter_map(|a| a.strip_prefix("unix:")).flat_map(|a| a.split(','));
        let path = parts.find_map(|part| part.strip_prefix("path=")).ok_or_else(|| wrong("no path to the session bus"))?;
        // SAFETY: it reads a number of the process and cannot fail.
        Bus::over(UnixStream::connect(path)?, unsafe { libc::getuid() })
    }

    /// Says who asks, as the socket itself proves it, and then `Hello`.
    fn over(mut stream: UnixStream, user: u32) -> Result<Bus> {
        let id: String = user.to_string().bytes().map(|b| format!("{b:02x}")).collect();
        stream.write_all(format!("\0AUTH EXTERNAL {id}\r\n").as_bytes())?;
        let mut answer = Vec::new();
        while !answer.ends_with(b"\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte)?;
            answer.push(byte[0]);
        }
        if !answer.starts_with(b"OK ") {
            return Err(wrong("the session bus refuses this user"));
        }
        stream.write_all(b"BEGIN\r\n")?;
        let mut bus = Bus { stream, serial: 0 };
        bus.call("org.freedesktop.DBus", "/org/freedesktop/DBus", "Hello", &[])?;
        Ok(bus)
    }

    fn inhibit(&mut self) -> Result<u32> {
        let body = self.call(SERVICE, PATH, "Inhibit", &[Value::Text("ezfs"), Value::Text("A joystick flies")])?;
        let cookie = body.get(..4).ok_or_else(|| wrong("no cookie from Inhibit"))?;
        Ok(u32::from_le_bytes(cookie.try_into().expect("four bytes")))
    }

    fn release(&mut self, cookie: u32) -> Result<()> {
        self.call(SERVICE, PATH, "UnInhibit", &[Value::Number(cookie)]).map(|_| ())
    }

    /// The body of the answer to a call. The interface has the service's
    /// name.
    fn call(&mut self, service: &str, path: &str, member: &str, args: &[Value]) -> Result<Vec<u8>> {
        self.serial += 1;
        self.stream.write_all(&Message::call(self.serial, service, path, service, member, args))?;
        loop {
            let (kind, answers, body) = self.message()?;
            match kind {
                _ if answers != Some(self.serial) => {}
                2 => return Ok(body),
                // An error's body begins with its text.
                3 => return Err(wrong(format!("{member}: {}", String::from_utf8_lossy(body.get(4..).unwrap_or_default()).trim_end_matches('\0')))),
                _ => {}
            }
        }
    }

    /// The next message: its type, the call it answers, and its body.
    fn message(&mut self) -> Result<(u8, Option<u32>, Vec<u8>)> {
        let mut head = [0u8; 16];
        self.stream.read_exact(&mut head)?;
        if head[0] != b'l' {
            return Err(wrong("a big-endian message"));
        }
        let number = |bytes: &[u8], at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("four bytes")));
        let (body, fields) = (number(&head, 4).unwrap_or(0) as usize, number(&head, 12).unwrap_or(0) as usize);
        // The most a bus passes on is 128 MiB; these answers are short.
        if body.max(fields) > 1 << 20 {
            return Err(wrong("a long message"));
        }
        let mut rest = vec![0; fields.next_multiple_of(8) + body];
        self.stream.read_exact(&mut rest)?;
        // REPLY_SERIAL is field 5, a `u`: 5, 1, 'u', 0, the number. Each
        // field begins at a multiple of 8.
        let answers = (0..fields).step_by(8).find(|&at| rest[at..].starts_with(&[5, 1, b'u', 0])).and_then(|at| number(&rest, at + 4));
        Ok((head[1], answers, rest.split_off(fields.next_multiple_of(8))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sticks::Axis;

    fn stick(value: i32, down: bool) -> Vec<(Stick, u32)> {
        vec![(Stick { axes: vec![Axis { code: 0, value, min: 0, max: 1000 }], buttons: vec![(0x120, down)], ..Default::default() }, 7)]
    }

    #[test]
    fn a_joystick_is_in_use_until_it_has_lain_still() {
        let mut used = Use::default();
        assert!(!used.see(&[], 0.0));
        assert!(used.see(&stick(500, false), 0.0));
        // Its sensor wanders: still at rest.
        assert!(used.see(&stick(505, false), IN_USE - 1.0));
        assert!(!used.see(&stick(495, false), IN_USE));
        // A button, or a slow push, a little in each frame.
        assert!(used.see(&stick(495, true), IN_USE + 1.0));
        assert!(!used.see(&stick(495, true), 2.0 * IN_USE + 1.0));
        let pushed: Vec<bool> = (0..40).map(|n| used.see(&stick(495 + n, true), 2.0 * IN_USE + 2.0 + f64::from(n))).collect();
        assert_eq!((pushed[0], pushed[39]), (false, true));
        // Pulled out, nothing holds.
        assert!(!used.see(&[], 2.0 * IN_USE + 50.0));
    }

    /// By hand, from the specification.
    #[test]
    fn a_call_is_laid_out_as_the_bus_reads_it() {
        let m = Message::call(3, "s.S", "/p", "s.S", "M", &[Value::Text("a"), Value::Number(9)]);
        #[rustfmt::skip]
        let expected: Vec<u8> = [
            &[b'l', 1, 0, 1, 12, 0, 0, 0, 3, 0, 0, 0, 72, 0, 0, 0][..],
            &[1, 1, b'o', 0, 2, 0, 0, 0, b'/', b'p', 0, 0, 0, 0, 0, 0],
            &[2, 1, b's', 0, 3, 0, 0, 0, b's', b'.', b'S', 0, 0, 0, 0, 0],
            &[3, 1, b's', 0, 1, 0, 0, 0, b'M', 0, 0, 0, 0, 0, 0, 0],
            &[6, 1, b's', 0, 3, 0, 0, 0, b's', b'.', b'S', 0, 0, 0, 0, 0],
            &[8, 1, b'g', 0, 2, b's', b'u', 0],
            &[1, 0, 0, 0, b'a', 0, 0, 0, 9, 0, 0, 0],
        ].concat();
        assert_eq!(m, expected);
    }

    /// Against a bus that answers: held with its cookie, and let go of
    /// with the same; an error is said in its own words.
    #[test]
    fn it_holds_and_lets_go() {
        let (ours, theirs) = UnixStream::pair().expect("a socket");
        let bus = std::thread::spawn(move || {
            let mut bus = Bus { stream: theirs, serial: 0 };
            let mut line = vec![0; "\0AUTH EXTERNAL 31303030\r\n".len()];
            bus.stream.read_exact(&mut line).unwrap();
            assert_eq!(line, b"\0AUTH EXTERNAL 31303030\r\n");
            bus.stream.write_all(b"OK 0123\r\n").unwrap();
            let mut begin = [0; 7];
            bus.stream.read_exact(&mut begin).unwrap();
            // A signal comes first, as after Hello on a real bus.
            for (n, (kind, answer)) in [(2, &[][..]), (2, &[42, 0, 0, 0]), (2, &[]), (3, b"\x02\0\0\0no\0")].into_iter().enumerate() {
                let (_, _, body) = bus.message().unwrap();
                if n == 2 {
                    assert_eq!(body, [42, 0, 0, 0]);
                }
                let send = |kind: u8, to: u32, body: &[u8]| [&[b'l', kind, 0, 1][..], &(body.len() as u32).to_le_bytes(), &[9, 0, 0, 0, 8, 0, 0, 0, 5, 1, b'u', 0], &to.to_le_bytes(), body].concat();
                bus.stream.write_all(&send(4, 0, b"")).unwrap();
                bus.stream.write_all(&send(kind, n as u32 + 1, answer)).unwrap();
            }
        });
        let mut ours = Bus::over(ours, 1000).unwrap();
        assert_eq!(ours.inhibit().unwrap(), 42);
        ours.release(42).unwrap();
        assert_eq!(ours.inhibit().unwrap_err().to_string(), "Inhibit: no");
        bus.join().unwrap();
    }
}
