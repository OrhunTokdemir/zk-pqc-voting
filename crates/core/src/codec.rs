// SPDX-License-Identifier: MIT OR Apache-2.0

//! Canonical binary serialization (postcard 1.x wire format).
//!
//! Signed objects are signed over these bytes. Decoding accepts only the canonical form: no trailing
//! bytes, and the value must re-encode to exactly the input (this rejects, for example, overlong
//! varints), so one value has one encoding.

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Error;

pub fn to_canonical_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, Error> {
    postcard::to_allocvec(value).map_err(|_| Error::Codec("encoding failed"))
}

pub fn from_canonical_bytes<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    let (value, rest) =
        postcard::take_from_bytes::<T>(bytes).map_err(|_| Error::Codec("malformed input"))?;
    if !rest.is_empty() {
        return Err(Error::Codec("trailing bytes"));
    }
    if to_canonical_bytes(&value)? != bytes {
        return Err(Error::Codec("non-canonical encoding"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct T {
        a: u32,
        b: String,
    }

    #[test]
    fn round_trip_and_rejections() {
        let v = T {
            a: 300,
            b: "oy".into(),
        };
        let bytes = to_canonical_bytes(&v).unwrap();
        assert_eq!(bytes, [0xac, 0x02, 2, b'o', b'y']);
        assert_eq!(from_canonical_bytes::<T>(&bytes).unwrap(), v);

        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            from_canonical_bytes::<T>(&trailing),
            Err(Error::Codec("trailing bytes"))
        );

        // 300 as an overlong varint (0xac 0x82 0x00) decodes to the same value but is not canonical.
        let overlong = [0xac, 0x82, 0x00, 2, b'o', b'y'];
        assert!(from_canonical_bytes::<T>(&overlong).is_err());
        assert!(from_canonical_bytes::<T>(&bytes[..3]).is_err());
    }
}
