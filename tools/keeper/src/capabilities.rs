//! The keeper's own answer to `Capabilities.GetCapabilities`.
//!
//! Bazel asks for the remote executor's capabilities at the start of
//! every build that has one, whether or not anything will run remotely.
//! The keeper answers that itself, so a build that draws nothing rents
//! nothing and sends nothing to the worker. The answer must agree with
//! the worker's NativeLink (`nativelink.json5`): SHA-256 digests, remote
//! execution on, results stored.
//!
//! The message is `build.bazel.remote.execution.v2.ServerCapabilities`
//! of the Remote Execution API, encoded here by hand: it is small and
//! fixed, and not worth a protobuf compiler.
//! https://github.com/bazelbuild/remote-apis/blob/main/build/bazel/remote/execution/v2/remote_execution.proto

/// `DigestFunction.Value.SHA256`.
const SHA256: u64 = 1;
/// `SymlinkAbsolutePathStrategy.Value.ALLOWED`.
const SYMLINKS_ALLOWED: u64 = 2;
/// The priorities a build may give its actions, lowest and highest.
pub const PRIORITY: (i32, i32) = (-1000, 1000);

/// The most bytes Bazel may put in one batch call. NativeLink is told to
/// accept messages several times larger (`max_decoding_message_size`).
pub const MAX_BATCH_BYTES: u64 = 4 * 1024 * 1024;

fn varint(mut value: u64, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// A field of wire type 0, a varint.
pub fn number(field: u64, value: u64, out: &mut Vec<u8>) {
    varint(field << 3, out);
    varint(value, out);
}

/// A field of wire type 2: a nested message or packed numbers.
pub fn bytes(field: u64, value: &[u8], out: &mut Vec<u8>) {
    varint((field << 3) | 2, out);
    varint(value.len() as u64, out);
    out.extend_from_slice(value);
}

/// `SemVer { major, minor }`.
fn version(major: u64, minor: u64) -> Vec<u8> {
    let mut out = Vec::new();
    number(1, major, &mut out);
    number(2, minor, &mut out);
    out
}

/// The encoded `ServerCapabilities`.
pub fn server_capabilities() -> Vec<u8> {
    let mut packed_sha256 = Vec::new();
    varint(SHA256, &mut packed_sha256);

    let mut update = Vec::new();
    number(1, 1, &mut update); // update_enabled

    let mut cache = Vec::new();
    bytes(1, &packed_sha256, &mut cache); // digest_functions
    bytes(2, &update, &mut cache); // action_cache_update_capabilities
    number(4, MAX_BATCH_BYTES, &mut cache); // max_batch_total_size_bytes
    number(5, SYMLINKS_ALLOWED, &mut cache); // symlink_absolute_path_strategy

    let mut execution = Vec::new();
    number(1, SHA256, &mut execution); // digest_function
    number(2, 1, &mut execution); // exec_enabled
    // execution_priority_capabilities: the priorities Bazel may ask for
    // (`--remote_execution_priority`); without a range it refuses any but
    // 0. The Mac's runner asks a `time` to go ahead of surveys and the
    // board's shards behind them (gallery/src/mac.rs, `priority`), which
    // NativeLink takes higher first.
    let mut range = Vec::new();
    number(1, PRIORITY.0 as i64 as u64, &mut range); // min_priority, int32
    number(2, PRIORITY.1 as i64 as u64, &mut range); // max_priority
    let mut priorities = Vec::new();
    bytes(1, &range, &mut priorities); // priorities
    bytes(3, &priorities, &mut execution);
    bytes(4, &packed_sha256, &mut execution); // digest_functions

    let mut out = Vec::new();
    bytes(1, &cache, &mut out); // cache_capabilities
    bytes(2, &execution, &mut out); // execution_capabilities
    bytes(4, &version(2, 0), &mut out); // low_api_version
    bytes(5, &version(2, 3), &mut out); // high_api_version
    out
}

/// One gRPC message as it goes over the wire: uncompressed, its length
/// as four bytes big-endian, then the message.
pub fn frame(message: &[u8]) -> Vec<u8> {
    let mut out = vec![0];
    out.extend_from_slice(&(message.len() as u32).to_be_bytes());
    out.extend_from_slice(message);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_are_little_endian_groups_of_seven_bits() {
        let encode = |value| {
            let mut out = Vec::new();
            varint(value, &mut out);
            out
        };
        assert_eq!(encode(1), [1]);
        assert_eq!(encode(300), [0xac, 0x02]);
        assert_eq!(encode(4 * 1024 * 1024), [0x80, 0x80, 0x80, 0x02]);
    }

    #[test]
    fn the_capabilities_are_as_protoc_encodes_them() {
        // `protoc --encode=build.bazel.remote.execution.v2.ServerCapabilities`
        // of the same message, worked out by hand from the wire format.
        let expected: &[u8] = &[
            0x0a, 0x0e, // cache_capabilities, 14 bytes
            0x0a, 0x01, 0x01, // digest_functions [SHA256]
            0x12, 0x02, 0x08, 0x01, // update_enabled
            0x20, 0x80, 0x80, 0x80, 0x02, // max_batch_total_size_bytes
            0x28, 0x02, // symlinks allowed
            0x12, 0x19, // execution_capabilities, 25 bytes
            0x08, 0x01, 0x10, 0x01, // digest_function, exec_enabled
            0x1a, 0x10, 0x0a, 0x0e, 0x08, 0x98, 0xf8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01, 0x10, 0xe8, 0x07, // priorities -1000 to 1000
            0x22, 0x01, 0x01, //
            0x22, 0x04, 0x08, 0x02, 0x10, 0x00, // low_api_version 2.0
            0x2a, 0x04, 0x08, 0x02, 0x10, 0x03, // high_api_version 2.3
        ];
        assert_eq!(server_capabilities(), expected);
        assert_eq!(&frame(&[7, 8])[..], [0, 0, 0, 0, 2, 7, 8]);
    }
}
