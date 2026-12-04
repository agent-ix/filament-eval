// SPDX-License-Identifier: AGPL-3.0-or-later
//! JCS encoding and canonical decimal strings.

use core::fmt;

use quire_canonical::Limits;
use serde_json::Value;

/// The JCS encoder refused a value.
#[derive(Debug)]
pub struct EncodeError(quire_canonical::Error);

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the value has no canonical JSON text: {}", self.0)
    }
}

impl std::error::Error for EncodeError {}

/// The RFC 8785 text of `value`.
pub(crate) fn jcs(value: &Value) -> Result<Vec<u8>, EncodeError> {
    quire_canonical::to_vec(value, Limits::new(u64::MAX)).map_err(EncodeError)
}

/// An integer as its canonical decimal string.
pub(crate) fn dec(amount: impl fmt::Display) -> Value {
    Value::String(amount.to_string())
}

/// Whether `text` is the canonical decimal form of a `u64`.
pub(crate) fn is_canonical_u64(text: &str) -> bool {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let no_leading_zero = text == "0" || !text.starts_with('0');
    digits && no_leading_zero && text.parse::<u64>().is_ok()
}

/// An RFC 6901 reference token.
pub(crate) fn token(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}
