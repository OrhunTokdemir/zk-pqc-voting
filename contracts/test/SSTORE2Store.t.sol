// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

import {Test} from "forge-std/Test.sol";
import {SSTORE2Store} from "../src/SSTORE2Store.sol";
import {ISSTORE2Store} from "../src/interfaces/ISSTORE2Store.sol";
import {U32} from "../src/U32.sol";

/// Chunks written as pointer code come back byte for byte; bad chunks and index overflow are refused; events
/// carry the writer so a reader can filter by the institution's address.
contract SSTORE2StoreTest is Test {
    bytes28 constant ID = bytes28(keccak256("election-1"));
    address constant WRITER = address(0xA11CE);

    SSTORE2Store store;

    function setUp() public {
        store = new SSTORE2Store();
    }

    /// Deterministic pseudo-random bytes of a given length.
    function _data(uint256 len, uint256 seed) internal pure returns (bytes memory d) {
        d = new bytes(len);
        for (uint256 i; i < len; i += 32) {
            bytes32 w = keccak256(abi.encode(seed, i));
            for (uint256 j; j < 32 && i + j < len; ++j) {
                d[i + j] = w[j];
            }
        }
    }

    function test_full_and_partial_chunks_round_trip() public {
        bytes[] memory chunks = new bytes[](2);
        chunks[0] = _data(store.MAX_CHUNK(), 1);
        chunks[1] = _data(1000, 2);
        address[] memory ptrs = store.write(ID, 0, chunks);
        assertEq(ptrs.length, 2);
        assertEq(store.read(ptrs[0]), chunks[0]);
        assertEq(store.read(ptrs[1]), chunks[1]);
        // Pointer code is STOP ‖ data, so calling a pointer does nothing.
        assertEq(ptrs[0].code.length, store.MAX_CHUNK() + 1);
        assertEq(uint8(ptrs[0].code[0]), 0x00);
    }

    function test_events_carry_writer_election_and_index() public {
        bytes[] memory chunks = new bytes[](2);
        chunks[0] = _data(10, 3);
        chunks[1] = _data(20, 4);
        // The pointer addresses are the store's next two CREATE addresses.
        address p0 = vm.computeCreateAddress(address(store), vm.getNonce(address(store)));
        address p1 = vm.computeCreateAddress(address(store), vm.getNonce(address(store)) + 1);
        vm.expectEmit(true, true, false, true, address(store));
        emit ISSTORE2Store.PointerCreated(WRITER, ID, 7, p0);
        vm.expectEmit(true, true, false, true, address(store));
        emit ISSTORE2Store.PointerCreated(WRITER, ID, 8, p1);
        vm.prank(WRITER);
        store.write(ID, 7, chunks);
    }

    function test_rejects_oversize_chunk() public {
        bytes[] memory chunks = new bytes[](1);
        chunks[0] = _data(store.MAX_CHUNK() + 1, 5);
        vm.expectRevert(ISSTORE2Store.ChunkTooLarge.selector);
        store.write(ID, 0, chunks);
    }

    function test_rejects_empty_chunk() public {
        bytes[] memory chunks = new bytes[](1);
        vm.expectRevert(ISSTORE2Store.EmptyChunk.selector);
        store.write(ID, 0, chunks);
    }

    function test_index_past_u32_reverts_instead_of_wrapping() public {
        bytes[] memory chunks = new bytes[](2);
        chunks[0] = _data(1, 6);
        chunks[1] = _data(1, 7);
        vm.expectRevert(U32.U32Overflow.selector);
        store.write(ID, type(uint32).max, chunks);
    }

    function test_reading_an_address_without_code_gives_nothing() public view {
        assertEq(store.read(address(0xBEEF)).length, 0);
    }

    function testFuzz_any_chunk_round_trips(bytes memory data) public {
        vm.assume(data.length > 0 && data.length <= store.MAX_CHUNK());
        bytes[] memory chunks = new bytes[](1);
        chunks[0] = data;
        address[] memory ptrs = store.write(ID, 0, chunks);
        assertEq(store.read(ptrs[0]), data);
    }
}
