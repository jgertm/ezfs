//! The sound on a television: cpal finds the default output of a
//! PulseAudio server whose sink takes Dolby TrueHD and DTS-HD. The
//! server here gives the answer of a Steam Deck on a television, in
//! `television.sink` (SteamOS, PipeWire 1.6.8, protocol 35, HDMI): the
//! reply to `GetSinkInfo` after its command and sequence number.

use cpal::traits::{DeviceTrait, HostTrait};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};

const SINK: &[u8] = include_bytes!("television.sink");

/// Commands and the reply, `pulsecore/native-common.h`.
const REPLY: u32 = 2;
const AUTH: u32 = 8;
const SET_CLIENT_NAME: u32 = 9;
const GET_SINK_INFO: u32 = 21;

/// A number of a tag structure: its tag and its bytes.
fn number(value: u32) -> Vec<u8> {
    [b"L".as_slice(), &value.to_be_bytes()].concat()
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

/// Answers the client's commands until it goes.
fn serve(mut client: UnixStream) {
    let mut header = [0; 20];
    while client.read_exact(&mut header).is_ok() {
        let mut command = vec![0; word(&header) as usize];
        client.read_exact(&mut command).unwrap();
        let answer = match word(&command[1..]) {
            AUTH => number(35),
            SET_CLIENT_NAME => number(1),
            GET_SINK_INFO => SINK.to_vec(),
            other => panic!("command {other}"),
        };
        let payload = [number(REPLY), command[5..10].to_vec(), answer].concat();
        header[..4].copy_from_slice(&(payload.len() as u32).to_be_bytes());
        client.write_all(&[header.as_slice(), &payload].concat()).unwrap();
    }
}

#[test]
fn a_television_is_the_default_output() {
    // A socket's path has at most 108 bytes: a short one, not TEST_TMPDIR.
    let socket = std::env::temp_dir().join(format!("ezfs-{}.pulse", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || listener.incoming().for_each(|client| serve(client.unwrap())));
    // SAFETY: the one test of its program; no other thread reads the environment.
    unsafe { std::env::set_var("PULSE_SERVER", format!("unix:{}", socket.display())) };
    let device = cpal::default_host().default_output_device();
    std::fs::remove_file(&socket).unwrap();
    let config = device.expect("the television").default_output_config().unwrap();
    assert_eq!((config.channels(), config.sample_rate()), (2, 48000));
}
