// SPDX-License-Identifier: MIT OR Apache-2.0

//! How the packet and the nullifier list are cut into transactions.

use core::ops::Range;

use crate::profile::{Fork, NullifierMode};

/// Largest SSTORE2 chunk: EIP-170's 24,576-byte code limit minus the leading STOP byte. Valid under both
/// Osaka and Amsterdam (EIP-7954 raises the limit there, but a pointer this size already costs the most a
/// block should take). The reader does not depend on it: the registry lists the pointers in order.
pub const CHUNK: usize = 24_575;

/// Byte ranges of the chunks of a `len`-byte packet.
pub fn chunks(len: usize) -> Vec<Range<usize>> {
    (0..len)
        .step_by(CHUNK)
        .map(|start| start..(start + CHUNK).min(len))
        .collect()
}

/// Consecutive runs of the chunk indices in `missing` (ascending), each at most `per_tx` long: one
/// `SSTORE2Store.write(firstIndex, …)` call each.
pub fn batches(missing: &[u32], per_tx: usize) -> Vec<Range<u32>> {
    let mut out: Vec<Range<u32>> = Vec::new();
    for &i in missing {
        match out.last_mut() {
            Some(r) if r.end == i && (r.end - r.start) < per_tx as u32 => r.end += 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// N_e per transaction. Batch mode costs ~1,100 gas per N_e (calldata, one SHA-256 round, event data);
/// slots mode adds a new storage slot each (22,100 gas under Osaka, ~108,000 with Amsterdam's state gas).
/// Both stay far under the per-transaction cap and half of a 60 M block.
pub const fn nullifiers_per_tx(mode: NullifierMode, _fork: Fork) -> usize {
    match mode {
        NullifierMode::Batch => 4096,
        NullifierMode::Slots => 256,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_cover_the_packet_exactly() {
        assert!(chunks(0).is_empty());
        assert_eq!(chunks(1), vec![0..1]);
        assert_eq!(chunks(CHUNK), vec![0..CHUNK]);
        assert_eq!(chunks(CHUNK + 1), vec![0..CHUNK, CHUNK..CHUNK + 1]);
        let n = 361_446;
        let c = chunks(n);
        assert_eq!(c.len(), 15);
        assert_eq!(c.iter().map(ExactSizeIterator::len).sum::<usize>(), n);
    }

    #[test]
    fn batches_follow_gaps_and_the_per_tx_limit() {
        assert_eq!(batches(&[0, 1, 2, 3, 4], 2), vec![0..2, 2..4, 4..5]);
        assert_eq!(batches(&[0, 2, 3, 7], 2), vec![0..1, 2..4, 7..8]);
        assert_eq!(batches(&[5, 6, 7], 1), vec![5..6, 6..7, 7..8]);
        assert!(batches(&[], 2).is_empty());
    }
}
