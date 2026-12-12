// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

/// @title EventOnlyNullifiers
/// @notice Measurement only, never deployed: the third answer of question S7.2 ("only an event"). Emits the
///         nullifiers with no storage at all: no count, no SHA-256 chain, no order or repeat check. Its gas is
///         the floor the two real modes of NullifierRegistry are compared with (crates/chain, example
///         `chain_gas`).
contract EventOnlyNullifiers {
    event NullifierBatch(address indexed writer, bytes28 indexed electionId, uint32 firstIndex, bytes32[] nullifiers);

    function recordBatch(bytes28 electionId, uint32 firstIndex, bytes32[] calldata nullifiers) external {
        emit NullifierBatch(msg.sender, electionId, firstIndex, nullifiers);
    }
}
