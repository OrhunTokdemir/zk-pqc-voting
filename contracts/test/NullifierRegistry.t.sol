// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

import {Test} from "forge-std/Test.sol";
import {NullifierRegistry} from "../src/NullifierRegistry.sol";
import {INullifierRegistry} from "../src/interfaces/INullifierRegistry.sol";

/// Both modes refuse a repeated N_e (Slots by its storage slot, Batch by strict order), keep the same count and
/// SHA-256 chain, and stop taking nullifiers after `close`. Writers do not affect each other.
contract NullifierRegistryTest is Test {
    bytes28 constant ID = bytes28(keccak256("election-1"));
    address constant INSTITUTION = address(0x1257);
    address constant STRANGER = address(0xBAD);

    NullifierRegistry reg;

    function setUp() public {
        reg = new NullifierRegistry();
    }

    /// n ascending nullifiers starting at `from` (step 3).
    function _list(uint256 from, uint256 n) internal pure returns (bytes32[] memory l) {
        l = new bytes32[](n);
        for (uint256 i; i < n; ++i) {
            l[i] = bytes32(from + 3 * i);
        }
    }

    /// The chain the contract keeps: acc_0 = 0, acc_i = sha256(acc_{i-1} ‖ N_i).
    function _chain(bytes32 acc, bytes32[] memory l) internal pure returns (bytes32) {
        for (uint256 i; i < l.length; ++i) {
            acc = sha256(abi.encodePacked(acc, l[i]));
        }
        return acc;
    }

    // --- Batch mode ---------------------------------------------------------------------------------------

    function test_batch_events_count_chain_and_close() public {
        bytes32[] memory a = _list(10, 4);
        bytes32[] memory b = _list(100, 3);
        vm.startPrank(INSTITUTION);
        vm.expectEmit(true, true, false, true, address(reg));
        emit INullifierRegistry.NullifierBatch(INSTITUTION, ID, 0, a);
        reg.recordBatch(ID, a);
        vm.expectEmit(true, true, false, true, address(reg));
        emit INullifierRegistry.NullifierBatch(INSTITUTION, ID, 4, b);
        reg.recordBatch(ID, b);

        bytes32 chain = _chain(_chain(bytes32(0), a), b);
        vm.expectEmit(true, true, false, true, address(reg));
        emit INullifierRegistry.NullifiersClosed(INSTITUTION, ID, 7, chain);
        reg.close(ID, 7);
        vm.stopPrank();

        INullifierRegistry.Election memory e = reg.get(INSTITUTION, ID);
        assertEq(uint8(e.mode), uint8(INullifierRegistry.Mode.Batch));
        assertTrue(e.closed);
        assertEq(e.count, 7);
        assertEq(e.chain, chain);
        assertEq(e.last, b[2]);
        // In Batch mode the events are the list; there are no per-nullifier slots.
        assertFalse(reg.isRecorded(INSTITUTION, ID, a[0]));
    }

    function test_batch_refuses_repeats_and_disorder() public {
        vm.startPrank(INSTITUTION);
        bytes32[] memory l = _list(10, 3);
        l[2] = l[1]; // repeat inside one batch
        vm.expectRevert(abi.encodeWithSelector(INullifierRegistry.NotAscending.selector, l[2]));
        reg.recordBatch(ID, l);

        reg.recordBatch(ID, _list(10, 3)); // 10, 13, 16
        bytes32[] memory again = new bytes32[](1);
        again[0] = bytes32(uint256(16)); // repeat across batches
        vm.expectRevert(abi.encodeWithSelector(INullifierRegistry.NotAscending.selector, again[0]));
        reg.recordBatch(ID, again);
        again[0] = bytes32(uint256(11)); // smaller than the last one
        vm.expectRevert(abi.encodeWithSelector(INullifierRegistry.NotAscending.selector, again[0]));
        reg.recordBatch(ID, again);
        vm.stopPrank();
    }

    function test_batch_refuses_zero() public {
        bytes32[] memory l = new bytes32[](1);
        vm.expectRevert(abi.encodeWithSelector(INullifierRegistry.NotAscending.selector, bytes32(0)));
        reg.recordBatch(ID, l);
    }

    /// However a sorted list is cut into batches, the count and chain are the same.
    function testFuzz_batch_cut_does_not_change_the_chain(uint256 seed, uint8 n, uint8 cut) public {
        n = uint8(bound(n, 2, 64));
        cut = uint8(bound(cut, 1, n - 1));
        bytes32[] memory all = new bytes32[](n);
        uint256 x = uint256(keccak256(abi.encode(seed))) >> 8; // room to add without overflow
        for (uint256 i; i < n; ++i) {
            x += 1 + (uint256(keccak256(abi.encode(seed, i))) % 1000);
            all[i] = bytes32(x);
        }
        bytes32[] memory a = new bytes32[](cut);
        bytes32[] memory b = new bytes32[](n - cut);
        for (uint256 i; i < n; ++i) {
            if (i < cut) a[i] = all[i];
            else b[i - cut] = all[i];
        }
        vm.prank(INSTITUTION);
        reg.recordBatch(ID, all);
        vm.startPrank(STRANGER);
        reg.recordBatch(ID, a);
        reg.recordBatch(ID, b);
        vm.stopPrank();
        assertEq(reg.get(INSTITUTION, ID).chain, reg.get(STRANGER, ID).chain);
        assertEq(reg.get(STRANGER, ID).count, n);
    }

    // --- Slots mode ---------------------------------------------------------------------------------------

    function test_slots_record_any_order_and_answer_membership() public {
        bytes32[] memory l = new bytes32[](3);
        l[0] = bytes32(uint256(30));
        l[1] = bytes32(uint256(10)); // order does not matter in Slots mode
        l[2] = bytes32(uint256(20));
        vm.startPrank(INSTITUTION);
        reg.recordEach(ID, l);
        reg.close(ID, 3);
        vm.stopPrank();
        INullifierRegistry.Election memory e = reg.get(INSTITUTION, ID);
        assertEq(uint8(e.mode), uint8(INullifierRegistry.Mode.Slots));
        assertEq(e.count, 3);
        assertEq(e.chain, _chain(bytes32(0), l));
        assertTrue(reg.isRecorded(INSTITUTION, ID, l[1]));
        assertFalse(reg.isRecorded(INSTITUTION, ID, bytes32(uint256(11))));
        assertFalse(reg.isRecorded(STRANGER, ID, l[1]));
    }

    function test_slots_refuse_repeats_within_and_across_calls() public {
        vm.startPrank(INSTITUTION);
        bytes32[] memory l = _list(10, 2);
        l[1] = l[0];
        vm.expectRevert(abi.encodeWithSelector(INullifierRegistry.Duplicate.selector, l[0]));
        reg.recordEach(ID, l);
        reg.recordEach(ID, _list(10, 2));
        vm.expectRevert(abi.encodeWithSelector(INullifierRegistry.Duplicate.selector, bytes32(uint256(13))));
        reg.recordEach(ID, _list(13, 1));
        vm.stopPrank();
    }

    // --- Rules shared by both modes ----------------------------------------------------------------------

    function test_mode_is_fixed_by_the_first_call() public {
        vm.startPrank(INSTITUTION);
        reg.recordBatch(ID, _list(10, 2));
        vm.expectRevert(INullifierRegistry.WrongMode.selector);
        reg.recordEach(ID, _list(100, 1));
        vm.stopPrank();
    }

    function test_close_checks_the_count_and_ends_the_list() public {
        vm.startPrank(INSTITUTION);
        vm.expectRevert(INullifierRegistry.BadCount.selector); // nothing recorded yet
        reg.close(ID, 0);
        reg.recordBatch(ID, _list(10, 2));
        vm.expectRevert(INullifierRegistry.BadCount.selector); // a batch went missing
        reg.close(ID, 3);
        reg.close(ID, 2);
        vm.expectRevert(INullifierRegistry.Closed.selector);
        reg.close(ID, 2);
        vm.expectRevert(INullifierRegistry.Closed.selector);
        reg.recordBatch(ID, _list(100, 1));
        vm.stopPrank();
    }

    function test_empty_lists_are_refused() public {
        bytes32[] memory none = new bytes32[](0);
        vm.expectRevert(INullifierRegistry.BadCount.selector);
        reg.recordBatch(ID, none);
        vm.expectRevert(INullifierRegistry.BadCount.selector);
        reg.recordEach(ID, none);
    }

    function test_writers_do_not_affect_each_other() public {
        vm.prank(STRANGER);
        reg.recordEach(ID, _list(10, 2));
        vm.prank(STRANGER);
        reg.close(ID, 2);
        // The institution can still use the same election id, in the other mode, with the same values.
        vm.startPrank(INSTITUTION);
        reg.recordBatch(ID, _list(10, 2));
        reg.close(ID, 2);
        vm.stopPrank();
        assertEq(reg.get(INSTITUTION, ID).chain, reg.get(STRANGER, ID).chain);
    }
}
