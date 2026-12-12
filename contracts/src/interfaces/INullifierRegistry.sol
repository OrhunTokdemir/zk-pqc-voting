// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

/// @title INullifierRegistry
/// @notice Publishes the nullifiers (N_e) of an election's counted ballots on Ethereum, in one of two modes
///         (task.md, phase 7; question S7.2 picks the default):
///         - `Slots`: one storage slot per N_e. The contract itself refuses a repeated N_e and anyone can ask
///           `isRecorded`; costs a new storage slot per ballot.
///         - `Batch`: the N_e go out in events, strictly ascending (so a repeat is impossible) and folded into a
///           SHA-256 chain kept in storage; a reader downloads the events and checks them against the chain.
///         Both modes keep the count and the SHA-256 chain, and end with `close`, after which nothing more can
///         be added.
/// @dev Records are kept per (writer, election), like the proof registry: a verifier reads the institution
///      address from the signed manifest. The chain is acc_0 = 0, acc_i = sha256(acc_{i-1} ‖ N_i), over the
///      N_e in the order they were recorded.
interface INullifierRegistry {
    /// @notice How a (writer, election) records its nullifiers; fixed by the first call.
    enum Mode {
        None,
        Slots,
        Batch
    }

    /// @notice What is known about `writer`'s nullifiers for one election.
    /// @param mode `None` until the first call.
    /// @param closed True after `close`; nothing can be added any more.
    /// @param count Nullifiers recorded so far.
    /// @param last The last nullifier recorded (Batch mode checks that the next one is larger).
    /// @param chain The SHA-256 chain over every nullifier recorded so far.
    struct Election {
        Mode mode;
        bool closed;
        uint32 count;
        bytes32 last;
        bytes32 chain;
    }

    /// @notice Batch mode: nullifiers `firstIndex ..` of `writer`'s list for `electionId`, ascending.
    event NullifierBatch(address indexed writer, bytes28 indexed electionId, uint32 firstIndex, bytes32[] nullifiers);
    /// @notice `writer` closed `electionId` with `count` nullifiers whose SHA-256 chain is `sha256Chain`.
    event NullifiersClosed(address indexed writer, bytes28 indexed electionId, uint32 count, bytes32 sha256Chain);

    /// @notice Slots mode: this nullifier is already recorded.
    error Duplicate(bytes32 nullifier);
    /// @notice Batch mode: the nullifiers are not strictly ascending (which also rules out repeats).
    error NotAscending(bytes32 nullifier);
    /// @notice The election was started in the other mode.
    error WrongMode();
    /// @notice The election is closed.
    error Closed();
    /// @notice An empty list, or `close` with a count that differs from what was recorded.
    error BadCount();

    /// @notice Slots mode: records each nullifier in its own storage slot; reverts on a repeat.
    function recordEach(bytes28 electionId, bytes32[] calldata nullifiers) external;

    /// @notice Batch mode: emits the nullifiers in one event; they must be strictly ascending, also across
    ///         calls.
    function recordBatch(bytes28 electionId, bytes32[] calldata nullifiers) external;

    /// @notice Closes the sender's list for `electionId`; `expectedCount` must equal the count recorded, so a
    ///         writer that lost a batch on the way cannot close an incomplete list.
    function close(bytes28 electionId, uint32 expectedCount) external;

    /// @notice `writer`'s state for `electionId`.
    function get(address writer, bytes28 electionId) external view returns (Election memory);

    /// @notice Slots mode: whether `writer` recorded `nullifier` for `electionId` (always false in Batch mode,
    ///         where the events are the list).
    function isRecorded(address writer, bytes28 electionId, bytes32 nullifier) external view returns (bool);
}
