//! Integration test for `goodnet::wire::WireSchema`.
//!
//! Defines a sample `Heartbeat` payload schema mirroring the
//! "Custom payload formats" section in `bridges/rust/README.md`,
//! round-trips a value through `serialize` + `parse`, and asserts
//! the schema's invariants (fixed `SIZE`, distinct `MSG_ID`,
//! length-rejecting `parse`).
//!
//! The test lives outside `goodnet/src/wire.rs`'s `#[cfg(test)] mod
//! tests` block on purpose: it exercises the trait from a downstream
//! consumer's vantage point — only the public API, no
//! `super::`-style internal access — so a future visibility
//! regression on `WireSchema` or the `be` helpers fails here first.

use goodnet::wire::{be, WireSchema};

/// A 16-byte heartbeat frame: 8-byte microsecond timestamp + 8-byte
/// monotonic sequence counter, both big-endian. Picked to be the
/// smallest non-trivial schema — two fields, no enum tags, no
/// variable-length data — so the example reads cleanly in the README.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Heartbeat {
    timestamp_us: u64,
    sequence: u64,
}

/// Schema marker for [`Heartbeat`]. Unit struct, never instantiated —
/// every call site reaches the trait constants and methods through
/// the type itself (`Heartbeat::SIZE`, `Heartbeat::serialize(..)`).
struct HeartbeatSchema;

impl WireSchema for HeartbeatSchema {
    type Value = Heartbeat;

    /// Placeholder routing key for the example. A real schema picks
    /// an id from the protocol-layer's reserved range.
    const MSG_ID: u32 = 0x0000_0001;

    /// 8 bytes timestamp + 8 bytes sequence.
    const SIZE: usize = 16;

    fn serialize(v: &Heartbeat, out: &mut [u8]) {
        debug_assert_eq!(out.len(), Self::SIZE);
        let (ts, seq) = out.split_at_mut(8);
        be::write_u64(ts.try_into().unwrap(), v.timestamp_us);
        be::write_u64(seq.try_into().unwrap(), v.sequence);
    }

    fn parse(bytes: &[u8]) -> Option<Heartbeat> {
        if bytes.len() != Self::SIZE {
            return None;
        }
        let timestamp_us = be::read_u64(&bytes[..8])?;
        let sequence = be::read_u64(&bytes[8..16])?;
        Some(Heartbeat { timestamp_us, sequence })
    }
}

#[test]
fn heartbeat_round_trip() {
    let hb = Heartbeat {
        timestamp_us: 1_715_000_000_000_000,
        sequence: 42,
    };

    // Caller allocates the fixed-shape buffer at the use site so the
    // dimension stays a compile-time constant. Mirrors the README
    // example verbatim.
    let mut buf = [0u8; HeartbeatSchema::SIZE];
    HeartbeatSchema::serialize(&hb, &mut buf);

    let decoded = HeartbeatSchema::parse(&buf).expect("parse must succeed on serialized buffer");
    assert_eq!(decoded, hb);
}

#[test]
fn heartbeat_msg_id_is_distinct_constant() {
    // Schemas are type-level singletons; the constant is reachable
    // without instantiating anything.
    assert_eq!(HeartbeatSchema::MSG_ID, 1);
    assert_eq!(HeartbeatSchema::SIZE, 16);
}

#[test]
fn heartbeat_parse_rejects_short_and_long_frames() {
    // Length mismatch — even one byte off — is a hard `None`.
    assert!(HeartbeatSchema::parse(&[0u8; 15]).is_none());
    assert!(HeartbeatSchema::parse(&[0u8; 17]).is_none());
    assert!(HeartbeatSchema::parse(&[]).is_none());
}
