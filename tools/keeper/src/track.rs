//! What the keeper reads of the calls it passes on, to follow each action
//! from queued to finished: the `Operation`s NativeLink streams back on
//! `Execute` and `WaitExecution`, and the `RequestMetadata` Bazel sends
//! with every call. Everything else passes through unread.
//!
//! The messages are those of the Remote Execution API and of Google's
//! long-running operations, decoded here by hand, as `capabilities.rs`
//! encodes its one message: the keeper needs a handful of fields.
//! https://github.com/bazelbuild/remote-apis/blob/main/build/bazel/remote/execution/v2/remote_execution.proto
//! https://github.com/googleapis/googleapis/blob/master/google/longrunning/operations.proto

/// A field of a protobuf message: its number and its value, for the
/// wire types the keeper reads.
#[derive(Debug, PartialEq)]
pub enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    /// Wire types 1 and 5, fixed 64 and 32 bits: skipped.
    Fixed,
}

fn varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// The fields of `message`, in order, as far as it can be read.
pub fn fields(message: &[u8]) -> Vec<(u64, Value<'_>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < message.len() {
        let Some(key) = varint(message, &mut at) else { break };
        let value = match key & 7 {
            0 => match varint(message, &mut at) {
                Some(value) => Value::Varint(value),
                None => break,
            },
            2 => {
                let Some(len) = varint(message, &mut at) else { break };
                let Some(end) = at.checked_add(len as usize).filter(|&end| end <= message.len()) else { break };
                let value = Value::Bytes(&message[at..end]);
                at = end;
                value
            }
            1 => {
                at += 8;
                Value::Fixed
            }
            5 => {
                at += 4;
                Value::Fixed
            }
            _ => break,
        };
        out.push((key >> 3, value));
    }
    out
}

fn bytes_of<'a>(message: &'a [u8], field: u64) -> Option<&'a [u8]> {
    fields(message).into_iter().rev().find_map(|(number, value)| match value {
        Value::Bytes(bytes) if number == field => Some(bytes),
        _ => None,
    })
}

fn varint_of(message: &[u8], field: u64) -> Option<u64> {
    fields(message).into_iter().rev().find_map(|(number, value)| match value {
        Value::Varint(value) if number == field => Some(value),
        _ => None,
    })
}

fn text_of(message: &[u8], field: u64) -> Option<String> {
    bytes_of(message, field).map(|bytes| String::from_utf8_lossy(bytes).into_owned())
}

/// `ExecutionStage.Value`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Unknown,
    CacheCheck,
    Queued,
    Executing,
    Completed,
}

impl Stage {
    fn of(value: u64) -> Stage {
        match value {
            1 => Stage::CacheCheck,
            2 => Stage::Queued,
            3 => Stage::Executing,
            4 => Stage::Completed,
            _ => Stage::Unknown,
        }
    }
}

/// How an action ended, as its last `Operation` says.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// It ran, and its command exited with this code.
    Exit(i32),
    /// It did not run to an exit: a gRPC status code other than OK, in
    /// the `ExecuteResponse` or the operation's `error`.
    Status(u32),
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Outcome::Exit(code) => write!(f, "exit {code}"),
            Outcome::Status(code) => write!(f, "status {code}"),
        }
    }
}

/// What one `google.longrunning.Operation` from `Execute` says.
#[derive(Debug, PartialEq)]
pub struct Update {
    pub stage: Stage,
    /// The action's digest, from `ExecuteOperationMetadata.action_digest`.
    pub action: Option<String>,
    /// Set when the operation is `done`.
    pub outcome: Option<Outcome>,
    /// What the worker says of the run, when done: seconds fetching
    /// (materialising) the inputs, running, and uploading the outputs.
    pub phases: Option<Phases>,
}

/// From `ActionResult.execution_metadata` (9), an `ExecutedActionMetadata`:
/// `input_fetch_start` (5) and `_completed` (6), `execution_start` (7)
/// and `_completed` (8), `output_upload_start` (9) and `_completed` (10),
/// each a `google.protobuf.Timestamp` (`seconds` 1, `nanos` 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Phases {
    pub fetch: f64,
    pub execute: f64,
    pub upload: f64,
}

fn seconds(metadata: &[u8], from: u64, to: u64) -> Option<f64> {
    let at = |field| {
        let stamp = bytes_of(metadata, field)?;
        Some(varint_of(stamp, 1).unwrap_or(0) as f64 + varint_of(stamp, 2).unwrap_or(0) as f64 / 1e9)
    };
    Some(at(to)? - at(from)?)
}

/// Reads an `Operation`: `metadata` (2) is an `Any` holding
/// `ExecuteOperationMetadata` (`stage` 1, `action_digest` 2), `done` (3),
/// `error` (4) a `google.rpc.Status` (`code` 1), `response` (5) an `Any`
/// holding `ExecuteResponse` (`result` 1, an `ActionResult` with
/// `exit_code` 4; `status` 3).
pub fn operation(message: &[u8]) -> Update {
    let metadata = bytes_of(message, 2).and_then(|any| bytes_of(any, 2)).unwrap_or_default();
    let stage = varint_of(metadata, 1).map_or(Stage::Unknown, Stage::of);
    let action = bytes_of(metadata, 2).and_then(|digest| text_of(digest, 1));
    let done = varint_of(message, 3) == Some(1);
    let phases = done
        .then(|| {
            let response = bytes_of(message, 5).and_then(|any| bytes_of(any, 2))?;
            let metadata = bytes_of(response, 1).and_then(|result| bytes_of(result, 9))?;
            Some(Phases { fetch: seconds(metadata, 5, 6)?, execute: seconds(metadata, 7, 8)?, upload: seconds(metadata, 9, 10)? })
        })
        .flatten();
    let outcome = done.then(|| {
        if let Some(code) = bytes_of(message, 4).and_then(|status| varint_of(status, 1)).filter(|&code| code != 0) {
            return Outcome::Status(code as u32);
        }
        let response = bytes_of(message, 5).and_then(|any| bytes_of(any, 2)).unwrap_or_default();
        if let Some(code) = bytes_of(response, 3).and_then(|status| varint_of(status, 1)).filter(|&code| code != 0) {
            return Outcome::Status(code as u32);
        }
        // int32 is sign-extended to 64 bits on the wire.
        let exit = bytes_of(response, 1).and_then(|result| varint_of(result, 4)).unwrap_or(0);
        Outcome::Exit(exit as i64 as i32)
    });
    Update { stage, action, outcome, phases }
}

/// Splits a stream of gRPC messages, as they arrive in pieces, into the
/// messages: each is a flag byte (1 for compressed), its length as four
/// bytes big-endian, and the message.
#[derive(Default)]
pub struct Frames {
    pending: Vec<u8>,
}

impl Frames {
    /// The messages `chunk` completes. Compressed ones are left out:
    /// neither Bazel nor NativeLink compresses unless asked to.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Vec<u8>> {
        self.pending.extend_from_slice(chunk);
        let mut out = Vec::new();
        loop {
            if self.pending.len() < 5 {
                return out;
            }
            let len = u32::from_be_bytes(self.pending[1..5].try_into().expect("four bytes")) as usize;
            if self.pending.len() < 5 + len {
                return out;
            }
            let message: Vec<u8> = self.pending.drain(..5 + len).collect();
            if message[0] == 0 {
                out.push(message[5..].to_vec());
            }
        }
    }
}

/// What Bazel says of the action a call is for, in the header
/// `build.bazel.remote.execution.v2.requestmetadata-bin`: a
/// `RequestMetadata`, base64-encoded as gRPC sends binary headers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metadata {
    /// `action_id` (2): the action's digest.
    pub action: String,
    /// `action_mnemonic` (5).
    pub mnemonic: String,
    /// `target_id` (6): the label.
    pub target: String,
    /// The checkout that asked, from the header `x-ezfs-checkout`
    /// that tools/bazel adds.
    pub checkout: String,
}

pub const METADATA_HEADER: &str = "build.bazel.remote.execution.v2.requestmetadata-bin";

pub fn metadata(header: Option<&[u8]>) -> Metadata {
    let Some(message) = header.and_then(base64) else { return Metadata::default() };
    Metadata {
        action: text_of(&message, 2).unwrap_or_default(),
        mnemonic: text_of(&message, 5).unwrap_or_default(),
        target: text_of(&message, 6).unwrap_or_default(),
        checkout: String::new(),
    }
}

/// The priority the keeper gives an action of the shared pool that Bazel
/// gave none: a picture or a clip of the gallery goes behind every
/// test, so that a build that only tests does not wait for another's
/// gallery. NativeLink takes a higher priority sooner.
pub fn priority(mnemonic: &str) -> Option<i32> {
    mnemonic.starts_with("GalleryScene").then_some(-100)
}

/// The body of an `Execute` call, one gRPC message holding an
/// `ExecuteRequest`, with `priority` as its `execution_policy` (7, an
/// `ExecutionPolicy` with `priority` 1, an int32): the field is added
/// at the end, where it stands for any before it. None for a body that
/// is not one uncompressed message.
pub fn with_priority(body: &[u8], priority: i32) -> Option<Vec<u8>> {
    let length = u32::from_be_bytes(body.get(1..5)?.try_into().ok()?) as usize;
    if body[0] != 0 || body.len() != 5 + length {
        return None;
    }
    let mut policy = vec![0x08];
    // A negative int32 is sent as the ten bytes of its 64 bits.
    let mut value = i64::from(priority) as u64;
    loop {
        let low = (value & 0x7f) as u8;
        value >>= 7;
        policy.push(if value == 0 { low } else { low | 0x80 });
        if value == 0 {
            break;
        }
    }
    let mut message = body[5..].to_vec();
    message.push(7 << 3 | 2);
    message.push(policy.len() as u8);
    message.extend(policy);
    let mut out = vec![0];
    out.extend((message.len() as u32).to_be_bytes());
    out.extend(message);
    Some(out)
}

/// Standard base64, padded or not, as gRPC's binary headers are.
fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let text: Vec<u8> = text.iter().copied().filter(|&c| c != b'=').collect();
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for chunk in text.chunks(4) {
        let mut word = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            word |= value(c)? << (18 - 6 * i);
        }
        let bytes = word.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    Some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::capabilities::{bytes, number};

    /// An `Operation` as NativeLink sends it: its stage, and when done,
    /// an `ExecuteResponse` with the exit code or a status.
    pub fn encode_operation(stage: u64, action: &str, done: Option<Outcome>) -> Vec<u8> {
        let mut digest = Vec::new();
        bytes(1, action.as_bytes(), &mut digest);
        number(2, 100, &mut digest);
        let mut metadata = Vec::new();
        number(1, stage, &mut metadata);
        bytes(2, &digest, &mut metadata);
        let mut any = Vec::new();
        bytes(1, b"type.googleapis.com/build.bazel.remote.execution.v2.ExecuteOperationMetadata", &mut any);
        bytes(2, &metadata, &mut any);
        let mut out = Vec::new();
        bytes(1, b"operations/1", &mut out);
        bytes(2, &any, &mut out);
        if let Some(outcome) = done {
            number(3, 1, &mut out);
            let mut response = Vec::new();
            match outcome {
                Outcome::Exit(code) => {
                    let mut result = Vec::new();
                    number(4, code as i64 as u64, &mut result);
                    bytes(1, &result, &mut response);
                }
                Outcome::Status(code) => {
                    let mut status = Vec::new();
                    number(1, u64::from(code), &mut status);
                    bytes(3, &status, &mut response);
                }
            }
            let mut any = Vec::new();
            bytes(1, b"type.googleapis.com/build.bazel.remote.execution.v2.ExecuteResponse", &mut any);
            bytes(2, &response, &mut any);
            bytes(5, &any, &mut out);
        }
        out
    }

    #[test]
    fn operations_say_their_stage_and_how_they_ended() {
        assert_eq!(
            operation(&encode_operation(2, "abc", None)),
            Update { stage: Stage::Queued, action: Some("abc".into()), outcome: None, phases: None }
        );
        assert_eq!(operation(&encode_operation(4, "abc", Some(Outcome::Exit(3)))).outcome, Some(Outcome::Exit(3)));
        assert_eq!(operation(&encode_operation(4, "abc", Some(Outcome::Exit(-1)))).outcome, Some(Outcome::Exit(-1)));
        assert_eq!(operation(&encode_operation(4, "abc", Some(Outcome::Status(4)))).outcome, Some(Outcome::Status(4)));
        // Garbage reads as nothing rather than failing.
        assert_eq!(operation(&[0xff, 0xff, 0xff]).stage, Stage::Unknown);
    }

    #[test]
    fn a_gallery_action_is_sent_behind_the_tests() {
        assert_eq!(priority("GallerySceneGpu"), Some(-100));
        assert_eq!(priority("TestRunner"), None);
        // An ExecuteRequest with an action digest (6) and a policy of
        // priority 5 already: the one added is the last, and holds.
        let request = [0x32, 0x02, 0x0a, 0x00, 0x3a, 0x02, 0x08, 0x05];
        let mut body = vec![0, 0, 0, 0, request.len() as u8];
        body.extend(request);
        let sent = with_priority(&body, -100).unwrap();
        assert_eq!(u32::from_be_bytes(sent[1..5].try_into().unwrap()) as usize, sent.len() - 5);
        let policies: Vec<i64> = fields(&sent[5..])
            .into_iter()
            .filter_map(|(number, value)| match value {
                Value::Bytes(policy) if number == 7 => varint_of(policy, 1).map(|v| v as i64),
                _ => None,
            })
            .collect();
        assert_eq!(policies, [5, -100]);
        assert_eq!(&sent[5..5 + request.len()], request);
        // Compressed, or not whole: left as it is.
        assert_eq!(with_priority(&[1, 0, 0, 0, 0], -100), None);
        assert_eq!(with_priority(&[0, 0, 0, 0, 9, 1], -100), None);
    }

    #[test]
    fn frames_are_found_across_chunks() {
        let mut frames = Frames::default();
        let one = crate::capabilities::frame(b"hello");
        let two = crate::capabilities::frame(b"");
        let all: Vec<u8> = [one.clone(), two.clone()].concat();
        assert!(frames.push(&all[..3]).is_empty());
        assert_eq!(frames.push(&all[3..]), vec![b"hello".to_vec(), Vec::new()]);
    }

    #[test]
    fn metadata_comes_from_its_header() {
        let mut message = Vec::new();
        bytes(2, b"d1g35t", &mut message);
        bytes(5, b"TestRunner", &mut message);
        bytes(6, b"//gallery:gpu_time", &mut message);
        // Base64 by the table, without padding, as grpc-java sends it.
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = Vec::new();
        for chunk in message.chunks(3) {
            let mut word = 0u32;
            for (i, &b) in chunk.iter().enumerate() {
                word |= u32::from(b) << (16 - 8 * i);
            }
            for i in 0..=chunk.len() {
                text.push(TABLE[((word >> (18 - 6 * i)) & 63) as usize]);
            }
        }
        assert_eq!(
            metadata(Some(&text)),
            Metadata { action: "d1g35t".into(), mnemonic: "TestRunner".into(), target: "//gallery:gpu_time".into(), checkout: String::new() }
        );
        assert_eq!(metadata(None), Metadata::default());
    }
}
