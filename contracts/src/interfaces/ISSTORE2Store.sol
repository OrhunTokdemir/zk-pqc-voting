// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

/// @title ISSTORE2Store
/// @notice Stores data as the runtime code of small "pointer" contracts (the SSTORE2 pattern): writing code is
///         much cheaper per byte than writing storage slots, and code can never be changed or removed.
/// @dev The Rust client (crates/chain) generates its bindings from this file, so the ABI is defined in one
///      place; the contract implements the interface, so the compiler keeps the two in step.
interface ISSTORE2Store {
    /// @notice A pointer contract was created for chunk `index` of `writer`'s data for `electionId`.
    /// @dev `writer` and `electionId` are topics: a reader asks `eth_getLogs` for the institution's
    ///      address (from the signed election manifest) and the election, and ignores everyone else.
    event PointerCreated(address indexed writer, bytes28 indexed electionId, uint32 index, address pointer);

    /// @notice A chunk was empty (an empty pointer could not be told apart from a missing one).
    error EmptyChunk();
    /// @notice A chunk was longer than `MAX_CHUNK` bytes.
    error ChunkTooLarge();
    /// @notice CREATE failed (out of gas, or the code was rejected).
    error DeployFailed();

    /// @notice Largest chunk: the EIP-170 code size limit (24,576 bytes on mainnet's Osaka rules) minus the one
    ///         STOP byte that starts every pointer. Amsterdam allows 64 KiB of code (EIP-7954), but one limit
    ///         that holds on every network keeps the writer simple; the reader does not depend on it.
    function MAX_CHUNK() external view returns (uint256);

    /// @notice Creates one pointer per chunk, in order, and returns their addresses.
    /// @param electionId The election the data belongs to (28 bytes, as in the manifest).
    /// @param firstIndex Index of the first chunk in the whole packet; chunk `i` gets `firstIndex + i`.
    /// @param chunks The data, each 1..MAX_CHUNK bytes.
    function write(bytes28 electionId, uint32 firstIndex, bytes[] calldata chunks)
        external
        returns (address[] memory pointers);

    /// @notice The data a pointer holds (its code without the leading STOP byte); empty if it has no code.
    function read(address pointer) external view returns (bytes memory data);
}
