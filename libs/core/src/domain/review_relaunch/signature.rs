use aws_lc_rs::hmac;

pub const SIGNATURE_HEADER: &str = "x-hub-signature-256";
const SIGNATURE_PREFIX: &str = "sha256=";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureError {
    Missing,
    Invalid,
}

/// Checks GitHub's `X-Hub-Signature-256` over the raw body, in constant time.
pub fn verify_signature(
    secret: &[u8],
    body: &[u8],
    header: Option<&str>,
) -> Result<(), SignatureError> {
    let header = header.ok_or(SignatureError::Missing)?;
    let tag = header
        .trim()
        .strip_prefix(SIGNATURE_PREFIX)
        .and_then(decode_hex)
        .ok_or(SignatureError::Invalid)?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    hmac::verify(&key, body, &tag).map_err(|_| SignatureError::Invalid)
}

/// Accepts `header` when one of `secrets` signed `body`.
pub fn verify_signature_with_any(
    secrets: &[&[u8]],
    body: &[u8],
    header: Option<&str>,
) -> Result<(), SignatureError> {
    let header = header.ok_or(SignatureError::Missing)?;
    secrets
        .iter()
        .any(|secret| verify_signature(secret, body, Some(header)).is_ok())
        .then_some(())
        .ok_or(SignatureError::Invalid)
}

/// The header GitHub would send for `body`.
pub fn sign(secret: &[u8], body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let tag = hmac::sign(&key, body);
    let hex: String = tag
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{SIGNATURE_PREFIX}{hex}")
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            let high = char::from(pair[0]).to_digit(16)?;
            let low = char::from(pair[1]).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"It's a Secret to Everybody";
    const BODY: &[u8] = b"Hello, World!";

    #[test]
    fn the_example_signature_of_the_github_documentation_is_valid() {
        let header = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        assert_eq!(verify_signature(SECRET, BODY, Some(header)), Ok(()));
        assert_eq!(sign(SECRET, BODY), header);
    }

    #[test]
    fn any_of_the_secrets_may_have_signed() {
        let header = sign(SECRET, BODY);
        let secrets: [&[u8]; 2] = [b"the app secret", SECRET];
        assert_eq!(
            verify_signature_with_any(&secrets, BODY, Some(&header)),
            Ok(())
        );
        assert_eq!(
            verify_signature_with_any(&secrets[..1], BODY, Some(&header)),
            Err(SignatureError::Invalid)
        );
        assert_eq!(
            verify_signature_with_any(&[], BODY, Some(&header)),
            Err(SignatureError::Invalid)
        );
        assert_eq!(
            verify_signature_with_any(&secrets, BODY, None),
            Err(SignatureError::Missing)
        );
    }

    #[test]
    fn a_signature_of_another_body_or_secret_is_invalid() {
        let header = sign(SECRET, BODY);
        assert_eq!(
            verify_signature(SECRET, b"Hello, World?", Some(&header)),
            Err(SignatureError::Invalid)
        );
        assert_eq!(
            verify_signature(b"another secret", BODY, Some(&header)),
            Err(SignatureError::Invalid)
        );
    }

    #[test]
    fn a_malformed_signature_is_invalid() {
        let valid = sign(SECRET, BODY);
        let hex = valid.trim_start_matches(SIGNATURE_PREFIX);
        for header in [
            hex.to_owned(),
            format!("sha1={hex}"),
            format!("sha256={}", &hex[2..]),
            format!("sha256={}zz", &hex[2..]),
            "sha256=".to_owned(),
            String::new(),
        ] {
            assert_eq!(
                verify_signature(SECRET, BODY, Some(&header)),
                Err(SignatureError::Invalid),
                "{header}"
            );
        }
    }

    #[test]
    fn a_missing_signature_is_missing() {
        assert_eq!(
            verify_signature(SECRET, BODY, None),
            Err(SignatureError::Missing)
        );
    }
}
