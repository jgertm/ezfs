//! AWS Signature Version 4, as R2's S3-compatible API takes it
//! (https://developers.cloudflare.com/r2/api/s3/api/; the algorithm:
//! https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html),
//! with HMAC-SHA-256 (RFC 2104) over `sha2`. Tested against AWS's own
//! worked example and RFC 4231.

use sha2::{Digest, Sha256};

/// HMAC-SHA-256 (RFC 2104): SHA-256's block is 64 bytes.
pub fn hmac(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let pad = |byte: u8| block.map(|b| b ^ byte);
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(message).finalize();
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize().into()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A URI's path or a query's part encoded as SigV4 wants it: every byte
/// but the unreserved ones, and `/` in a path.
pub fn encode(text: &str, path: bool) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b'/' if path => out.push('/'),
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out
}

pub struct Credentials<'a> {
    pub access_key: &'a str,
    pub secret: &'a str,
    pub region: &'a str,
}

/// A request to sign: the path already encoded, the query's pairs, and
/// the headers that are signed, besides `x-amz-date` and
/// `x-amz-content-sha256`, which `sign` adds.
pub struct Request<'a> {
    pub method: &'a str,
    pub host: &'a str,
    pub path: &'a str,
    pub query: &'a [(&'a str, &'a str)],
    pub headers: &'a [(&'a str, &'a str)],
    pub payload_sha256: &'a str,
    /// `YYYYMMDDTHHMMSSZ`.
    pub time: &'a str,
}

/// The headers to send: those given, `host`, `x-amz-date`,
/// `x-amz-content-sha256` and `authorization`.
pub fn sign(credentials: &Credentials, request: &Request) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = request.headers.iter().map(|(n, v)| (n.to_ascii_lowercase(), v.trim().to_string())).collect();
    headers.push(("host".into(), request.host.into()));
    headers.push(("x-amz-content-sha256".into(), request.payload_sha256.into()));
    headers.push(("x-amz-date".into(), request.time.into()));
    headers.sort();
    let mut query: Vec<(String, String)> = request.query.iter().map(|(k, v)| (encode(k, false), encode(v, false))).collect();
    query.sort();
    let canonical_query = query.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
    let canonical_headers: String = headers.iter().map(|(n, v)| format!("{n}:{v}\n")).collect();
    let signed = headers.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(";");
    let canonical = [request.method, request.path, &canonical_query, &canonical_headers, &signed, request.payload_sha256].join("\n");
    let date = &request.time[..8];
    let scope = format!("{date}/{}/s3/aws4_request", credentials.region);
    let to_sign = ["AWS4-HMAC-SHA256", request.time, &scope, &hex(&Sha256::digest(canonical.as_bytes()))].join("\n");
    let key = [date, credentials.region, "s3", "aws4_request"]
        .iter()
        .fold(format!("AWS4{}", credentials.secret).into_bytes(), |key, part| hmac(&key, part.as_bytes()).to_vec());
    let signature = hex(&hmac(&key, to_sign.as_bytes()));
    headers.push((
        "authorization".into(),
        format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={signature}", credentials.access_key),
    ));
    headers
}

/// `YYYYMMDDTHHMMSSZ` for a time in seconds since 1970, UTC.
pub fn amz_time(seconds: u64) -> String {
    let (days, of_day) = ((seconds / 86_400) as i64, seconds % 86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", of_day / 3600, of_day / 60 % 60, of_day % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 4231, test cases 1 and 2.
    #[test]
    fn hmac_is_rfc_4231s() {
        assert_eq!(hex(&hmac(&[0x0b; 20], b"Hi There")), "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        assert_eq!(hex(&hmac(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    /// AWS's worked example of a GET of an object with a range: "Example:
    /// GET Object" in sig-v4-header-based-auth.html.
    #[test]
    fn signatures_are_awss() {
        let empty = hex(&Sha256::digest(b""));
        let credentials = Credentials { access_key: "AKIAIOSFODNN7EXAMPLE", secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", region: "us-east-1" };
        let request = Request {
            method: "GET",
            host: "examplebucket.s3.amazonaws.com",
            path: "/test.txt",
            query: &[],
            headers: &[("Range", "bytes=0-9")],
            payload_sha256: &empty,
            time: "20130524T000000Z",
        };
        let headers = sign(&credentials, &request);
        let authorization = &headers.iter().find(|(n, _)| n == "authorization").unwrap().1;
        assert_eq!(
            authorization,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    #[test]
    fn times_and_paths_are_written_as_sigv4_wants() {
        assert_eq!(amz_time(1_369_353_600), "20130524T000000Z");
        assert_eq!(amz_time(1_796_428_799), "20261204T235959Z");
        assert_eq!(encode("a b/c+d~", true), "a%20b/c%2Bd~");
        assert_eq!(encode("a/b", false), "a%2Fb");
    }
}
