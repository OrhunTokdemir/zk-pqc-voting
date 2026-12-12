// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

/// @title IProofRegistry
/// @notice Write-once record of where an election's result packet lives and what it hashes to, so that anyone
///         can find, read and check the packet with nothing but an Ethereum node.
/// @dev Records are kept per (writer, election): anyone may register, but only into their own space. A
///      verifier reads the record of the institution address named in the signed election manifest, so
///      nobody can block or replace the institution's record by registering first (docs/decisions.md, "Faz 7",
///      access model).
interface IProofRegistry {
    /// @notice Where a packet lives and what it hashes to.
    /// @param createdAt Block number of the registration (0 means "no record").
    /// @param totalLength Packet length in bytes.
    /// @param packetSha256 SHA-256 of the whole packet (the project's hash; Keccak is not used for our data).
    /// @param store The SSTORE2Store that created the pointers.
    /// @param pointers The pointer contracts, in packet order; their data concatenated is the packet.
    struct Record {
        uint64 createdAt;
        uint32 totalLength;
        bytes32 packetSha256;
        address store;
        address[] pointers;
    }

    /// @notice `writer` registered the packet of `electionId`.
    event Registered(
        address indexed writer, bytes28 indexed electionId, bytes32 packetSha256, uint32 length, uint32 chunks
    );

    /// @notice The sender already has a record for this election (records are write-once).
    error AlreadyRegistered();
    /// @notice No pointers, or a zero length.
    error EmptyRecord();
    /// @notice The pointers' code does not add up to `totalLength` (or a pointer has no SSTORE2 data).
    error LengthMismatch();

    /// @notice Registers the sender's packet for `electionId`. Checks that every pointer holds SSTORE2 data
    ///         and that their lengths add up to `totalLength`; the SHA-256 is checked by the reader.
    function register(
        bytes28 electionId,
        address store,
        bytes32 packetSha256,
        uint32 totalLength,
        address[] calldata pointers
    ) external;

    /// @notice `writer`'s record for `electionId` (all zero if there is none).
    function get(address writer, bytes28 electionId) external view returns (Record memory);
}
