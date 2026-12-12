// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

import {ISSTORE2Store} from "./interfaces/ISSTORE2Store.sol";
import {U32} from "./U32.sol";

/// @title SSTORE2Store
/// @notice Writes data chunks as the code of pointer contracts and reads them back. See ISSTORE2Store.
/// @dev Adapted from OrhunTokdemir/eth-data-storage-cost@5755c00 (contracts/src/SSTORE2Store.sol, same
///      author): the election id is the manifest's 28 bytes, events carry the writer, empty chunks are refused.
///      Pointer code = 0x00 (STOP, so calling a pointer does nothing) ‖ data.
contract SSTORE2Store is ISSTORE2Store {
    /// @inheritdoc ISSTORE2Store
    uint256 public constant MAX_CHUNK = 24_575;

    /// @inheritdoc ISSTORE2Store
    function write(bytes28 electionId, uint32 firstIndex, bytes[] calldata chunks)
        external
        returns (address[] memory pointers)
    {
        pointers = new address[](chunks.length);
        for (uint256 i; i < chunks.length; ++i) {
            pointers[i] = _deploy(chunks[i]);
            // The CREATE above runs only our fixed creation code, which cannot call back into this contract,
            // so no reentrancy can reorder these events.
            // forge-lint: disable-next-line(reentrancy-events)
            emit PointerCreated(msg.sender, electionId, U32.from(uint256(firstIndex) + i), pointers[i]);
        }
    }

    /// @inheritdoc ISSTORE2Store
    function read(address pointer) external view returns (bytes memory data) {
        uint256 size = pointer.code.length;
        if (size == 0) return data;
        data = new bytes(size - 1);
        assembly ("memory-safe") {
            // Copy the code after the STOP byte into `data`'s body.
            extcodecopy(pointer, add(data, 0x20), 1, sub(size, 1))
        }
    }

    /// @dev Creates one pointer holding `data`.
    function _deploy(bytes calldata data) private returns (address pointer) {
        if (data.length == 0) revert EmptyChunk();
        if (data.length > MAX_CHUNK) revert ChunkTooLarge();
        // Creation code (solmate's SSTORE2): returns everything after its own 11 bytes as the runtime code.
        //   PUSH1 0x0B  MSIZE  DUP2  CODESIZE  SUB  DUP1  SWAP3  MSIZE  CODECOPY  RETURN
        bytes memory creation = abi.encodePacked(hex"600B5981380380925939F3", hex"00", data);
        assembly ("memory-safe") {
            pointer := create(0, add(creation, 0x20), mload(creation))
        }
        if (pointer == address(0)) revert DeployFailed();
    }
}
