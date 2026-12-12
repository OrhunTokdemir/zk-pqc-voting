// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

import {INullifierRegistry} from "./interfaces/INullifierRegistry.sol";
import {U32} from "./U32.sol";

/// @title NullifierRegistry
/// @notice Publishes an election's nullifiers (N_e) per writer, in Slots or Batch mode. See INullifierRegistry.
contract NullifierRegistry is INullifierRegistry {
    /// @dev writer => election id => state.
    mapping(address => mapping(bytes28 => Election)) private _elections;
    /// @dev Slots mode only: writer => election id => nullifier => recorded.
    mapping(address => mapping(bytes28 => mapping(bytes32 => bool))) private _seen;

    /// @inheritdoc INullifierRegistry
    function recordEach(bytes28 electionId, bytes32[] calldata nullifiers) external {
        Election storage e = _start(electionId, nullifiers.length, Mode.Slots);
        mapping(bytes32 => bool) storage seen = _seen[msg.sender][electionId];
        bytes32 chain = e.chain;
        for (uint256 i; i < nullifiers.length; ++i) {
            bytes32 n = nullifiers[i];
            if (seen[n]) revert Duplicate(n);
            seen[n] = true;
            chain = sha256(abi.encodePacked(chain, n));
        }
        e.count = U32.from(uint256(e.count) + nullifiers.length);
        e.last = nullifiers[nullifiers.length - 1];
        e.chain = chain;
    }

    /// @inheritdoc INullifierRegistry
    function recordBatch(bytes28 electionId, bytes32[] calldata nullifiers) external {
        Election storage e = _start(electionId, nullifiers.length, Mode.Batch);
        uint32 firstIndex = e.count;
        // Strictly ascending from the last nullifier of the previous batch (or from 0 for the first): no
        // nullifier can appear twice in the list, and the order is the same however the batches are cut.
        // N_e = 0 is not a valid nullifier (it would need a Poseidon2 output of all zeros), so starting from 0
        // loses nothing.
        bytes32 prev = e.last;
        bytes32 chain = e.chain;
        for (uint256 i; i < nullifiers.length; ++i) {
            bytes32 n = nullifiers[i];
            if (n <= prev) revert NotAscending(n);
            chain = sha256(abi.encodePacked(chain, n));
            prev = n;
        }
        e.count = U32.from(uint256(firstIndex) + nullifiers.length);
        e.last = prev;
        e.chain = chain;
        emit NullifierBatch(msg.sender, electionId, firstIndex, nullifiers);
    }

    /// @inheritdoc INullifierRegistry
    function close(bytes28 electionId, uint32 expectedCount) external {
        Election storage e = _elections[msg.sender][electionId];
        if (e.closed) revert Closed();
        // A list is closed only after something was recorded, and only with the count the writer expects.
        if (e.mode == Mode.None || e.count != expectedCount) revert BadCount();
        e.closed = true;
        emit NullifiersClosed(msg.sender, electionId, e.count, e.chain);
    }

    /// @inheritdoc INullifierRegistry
    function get(address writer, bytes28 electionId) external view returns (Election memory) {
        return _elections[writer][electionId];
    }

    /// @inheritdoc INullifierRegistry
    function isRecorded(address writer, bytes28 electionId, bytes32 nullifier) external view returns (bool) {
        return _seen[writer][electionId][nullifier];
    }

    /// @dev Shared checks of both record functions; fixes the mode on the first call.
    function _start(bytes28 electionId, uint256 length, Mode mode) private returns (Election storage e) {
        if (length == 0) revert BadCount();
        e = _elections[msg.sender][electionId];
        if (e.closed) revert Closed();
        if (e.mode == Mode.None) {
            e.mode = mode;
        } else if (e.mode != mode) {
            revert WrongMode();
        }
    }
}
