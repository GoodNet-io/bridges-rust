//! Payload format primitives — Rust mirror of `sdk/cpp/wire.hpp`
//! from the kernel C++ surface.
//!
//! A [`WireSchema`] impl is stateless and pins the shape of one
//! typed payload at the wire level: a protocol-layer routing key
//! (`MSG_ID`), a fixed wire-frame length (`SIZE`), and a
//! `serialize` / `parse` pair. Implementers are zero-sized unit
//! structs; nothing about a schema lives at runtime past its
//! type identity.
//!
//! ## Why `&mut [u8]` instead of `[u8; SIZE]`
//!
//! The C++ side returns `std::array<std::uint8_t, size>` directly
//! because `size` is a `static constexpr` reachable at the type
//! level. Stable Rust cannot use an associated `const SIZE: usize`
//! as the length of a returned array (`fn serialize(..) -> [u8; Self::SIZE]`
//! requires `#![feature(generic_const_exprs)]`), so the trait takes
//! a caller-allocated `&mut [u8]` out-buffer and asserts its length
//! in debug builds. Callers that want the static-shape ergonomics
//! the C++ side enjoys write the array at the call site:
//!
//! ```ignore
//! let mut buf = [0u8; MySchema::SIZE];
//! MySchema::serialize(&value, &mut buf);
//! ```
//!
//! …which keeps the array dimension a compile-time constant for
//! downstream code while leaving the trait object-safe-ish and
//! callable from generic contexts.
//!
//! ## `parse` returns `Option`, not `Result`
//!
//! Mirrors the C++ `std::optional<value_type>` exactly. A schema
//! says "these bytes are not a valid frame of mine" with a single
//! `None`; the caller decides whether that means "drop the frame",
//! "log and continue", or "promote to `Error::WireDecode`" at the
//! kernel boundary. Schemas do not invent their own error taxonomy.

/// Stateless per-payload schema. Every typed message format
/// implements this trait exactly once on a unit struct.
///
/// The `'static` bound enforces that schemas carry no borrowed
/// state — they are type-level singletons, not values. `Sized` is
/// implied by the unit-struct convention but spelled out so the
/// trait stays usable as a generic constraint with the usual
/// `T: WireSchema` shape.
pub trait WireSchema: 'static + Sized {
    /// In-memory representation of one decoded payload.
    type Value;

    /// Protocol-layer routing key. The kernel dispatches inbound
    /// frames whose envelope carries this id to the handler that
    /// registered against the same schema.
    const MSG_ID: u32;

    /// Fixed wire-frame length in bytes. `serialize` writes exactly
    /// this many bytes; `parse` rejects any input whose length is
    /// not `SIZE`.
    const SIZE: usize;

    /// Encode `v` into exactly `Self::SIZE` bytes written to `out`.
    ///
    /// Implementations should `debug_assert_eq!(out.len(), Self::SIZE)`
    /// at entry; the trait does not enforce the length statically
    /// because stable Rust cannot return `[u8; Self::SIZE]` from a
    /// trait method (see the module-level doc).
    fn serialize(v: &Self::Value, out: &mut [u8]);

    /// Decode `bytes` into a `Value`. Returns `None` when:
    ///
    /// - `bytes.len() != Self::SIZE`, or
    /// - the bytes are the right length but do not decode into a
    ///   valid `Value` (e.g. an enum tag outside its permitted range).
    ///
    /// The caller decides whether `None` is fatal at the kernel
    /// boundary or just "drop this frame and move on".
    fn parse(bytes: &[u8]) -> Option<Self::Value>;
}

/// Fixed-size big-endian integer encode/decode helpers.
///
/// Most schemas pack their fields as big-endian primitives — the
/// kernel wire format is network-byte-order throughout, matching
/// `sdk/cpp/wire.hpp`'s helper conventions. These wrappers exist
/// so a schema implementation does not have to repeat the
/// `try_into().unwrap()` boilerplate around `u{16,32,64}::from_be_bytes`
/// and the array-typed `to_be_bytes` writes.
pub mod be {
    use core::convert::TryInto;

    /// Write `v` as 2 big-endian bytes into `buf`.
    #[inline]
    pub fn write_u16(buf: &mut [u8; 2], v: u16) {
        *buf = v.to_be_bytes();
    }

    /// Write `v` as 4 big-endian bytes into `buf`.
    #[inline]
    pub fn write_u32(buf: &mut [u8; 4], v: u32) {
        *buf = v.to_be_bytes();
    }

    /// Write `v` as 8 big-endian bytes into `buf`.
    #[inline]
    pub fn write_u64(buf: &mut [u8; 8], v: u64) {
        *buf = v.to_be_bytes();
    }

    /// Read a big-endian `u16` from the first 2 bytes of `bytes`.
    /// Returns `None` when `bytes.len() < 2`.
    #[inline]
    pub fn read_u16(bytes: &[u8]) -> Option<u16> {
        let arr: [u8; 2] = bytes.get(..2)?.try_into().ok()?;
        Some(u16::from_be_bytes(arr))
    }

    /// Read a big-endian `u32` from the first 4 bytes of `bytes`.
    /// Returns `None` when `bytes.len() < 4`.
    #[inline]
    pub fn read_u32(bytes: &[u8]) -> Option<u32> {
        let arr: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
        Some(u32::from_be_bytes(arr))
    }

    /// Read a big-endian `u64` from the first 8 bytes of `bytes`.
    /// Returns `None` when `bytes.len() < 8`.
    #[inline]
    pub fn read_u64(bytes: &[u8]) -> Option<u64> {
        let arr: [u8; 8] = bytes.get(..8)?.try_into().ok()?;
        Some(u64::from_be_bytes(arr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sample schema used by the unit tests: a 12-byte frame that
    /// packs a `u32` tag and a `u64` counter, both big-endian.
    /// Intentionally distinct from the integration test's
    /// `Heartbeat` so the two suites stay independent.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Sample {
        tag: u32,
        counter: u64,
    }

    struct SampleSchema;

    impl WireSchema for SampleSchema {
        type Value = Sample;
        const MSG_ID: u32 = 0xDEAD_BEEF;
        const SIZE: usize = 12;

        fn serialize(v: &Sample, out: &mut [u8]) {
            debug_assert_eq!(out.len(), Self::SIZE);
            let (tag_buf, counter_buf) = out.split_at_mut(4);
            be::write_u32(tag_buf.try_into().unwrap(), v.tag);
            be::write_u64(counter_buf.try_into().unwrap(), v.counter);
        }

        fn parse(bytes: &[u8]) -> Option<Sample> {
            if bytes.len() != Self::SIZE {
                return None;
            }
            let tag = be::read_u32(&bytes[..4])?;
            let counter = be::read_u64(&bytes[4..12])?;
            Some(Sample { tag, counter })
        }
    }

    #[test]
    fn round_trip_preserves_value() {
        let v = Sample { tag: 0x1122_3344, counter: 0x5566_7788_99AA_BBCC };
        let mut buf = [0u8; SampleSchema::SIZE];
        SampleSchema::serialize(&v, &mut buf);

        // Big-endian on the wire: high byte first.
        assert_eq!(&buf[..4], &[0x11, 0x22, 0x33, 0x44]);
        assert_eq!(&buf[4..], &[0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC]);

        let decoded = SampleSchema::parse(&buf).expect("parse on serialized buffer");
        assert_eq!(decoded, v);
    }

    #[test]
    fn parse_rejects_wrong_length() {
        // Too short.
        assert!(SampleSchema::parse(&[0u8; 11]).is_none());
        // Too long.
        assert!(SampleSchema::parse(&[0u8; 13]).is_none());
        // Empty.
        assert!(SampleSchema::parse(&[]).is_none());
    }

    #[test]
    fn be_helpers_match_stdlib() {
        // Cross-check the helpers against the stdlib reference so a
        // future "optimisation" of the helpers cannot silently change
        // the byte order.
        let mut b16 = [0u8; 2];
        be::write_u16(&mut b16, 0x0102);
        assert_eq!(b16, 0x0102u16.to_be_bytes());
        assert_eq!(be::read_u16(&b16), Some(0x0102));

        let mut b32 = [0u8; 4];
        be::write_u32(&mut b32, 0x0102_0304);
        assert_eq!(b32, 0x0102_0304u32.to_be_bytes());
        assert_eq!(be::read_u32(&b32), Some(0x0102_0304));

        let mut b64 = [0u8; 8];
        be::write_u64(&mut b64, 0x0102_0304_0506_0708);
        assert_eq!(b64, 0x0102_0304_0506_0708u64.to_be_bytes());
        assert_eq!(be::read_u64(&b64), Some(0x0102_0304_0506_0708));

        // Short slices return None rather than panic.
        assert_eq!(be::read_u16(&[0u8; 1]), None);
        assert_eq!(be::read_u32(&[0u8; 3]), None);
        assert_eq!(be::read_u64(&[0u8; 7]), None);
    }
}
