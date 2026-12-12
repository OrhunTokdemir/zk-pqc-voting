// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

import {IProofRegistry} from "./interfaces/IProofRegistry.sol";
import {U32} from "./U32.sol";

/// @title ProofRegistry
/// @notice Write-once record, per (writer, election), of the SSTORE2 pointers that hold an election's result
///         packet. See IProofRegistry.
/// @dev Adapted from OrhunTokdemir/eth-data-storage-cost@5755c00 (contracts/src/ProofRegistry.sol, same
///      author). Changes: records are keyed by the sender as well (no first-come squatting of a public election
///      id), the integrity hash is SHA-256 instead of Keccak-256, only SSTORE2 storage remains (the cost study's
///      other kinds are gone), and the pointers' lengths are checked against the stated packet length.
contract ProofRegistry is IProofRegistry {
    /// @dev writer => election id => record.
    mapping(address => mapping(bytes28 => Record)) private _records;

    /// @inheritdoc IProofRegistry
    function register(
        bytes28 electionId,
        address store,
        bytes32 packetSha256,
        uint32 totalLength,
        address[] calldata pointers
    ) external {
        Record storage r = _records[msg.sender][electionId];
        if (r.createdAt != 0) revert AlreadyRegistered();
        if (pointers.length == 0 || totalLength == 0) revert EmptyRecord();

        // Every pointer must hold SSTORE2 data (a STOP byte and at least one data byte), and the data must add
        // up to the stated length. This catches a writer that registers before all chunks exist, or lists them
        // wrongly; whether the bytes are the right ones is the SHA-256's job, checked by the reader.
        uint256 sum = 0;
        for (uint256 i; i < pointers.length; ++i) {
            uint256 size = pointers[i].code.length;
            if (size < 2) revert LengthMismatch();
            sum += size - 1;
        }
        if (sum != totalLength) revert LengthMismatch();

        // forge-lint: disable-next-line(unsafe-typecast)
        r.createdAt = uint64(block.number); // block numbers stay below 2^64 for any foreseeable time
        r.totalLength = totalLength;
        r.packetSha256 = packetSha256;
        r.store = store;
        r.pointers = pointers;
        emit Registered(msg.sender, electionId, packetSha256, totalLength, U32.from(pointers.length));
    }

    /// @inheritdoc IProofRegistry
    function get(address writer, bytes28 electionId) external view returns (Record memory) {
        return _records[writer][electionId];
    }
}
