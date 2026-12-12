// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

import {Test} from "forge-std/Test.sol";
import {ProofRegistry} from "../src/ProofRegistry.sol";
import {IProofRegistry} from "../src/interfaces/IProofRegistry.sol";
import {SSTORE2Store} from "../src/SSTORE2Store.sol";

/// Records are write-once per (writer, election): a stranger who registers first does not block or replace the
/// institution's record. The stated length must match the pointers' data.
contract ProofRegistryTest is Test {
    bytes28 constant ID = bytes28(keccak256("election-1"));
    address constant INSTITUTION = address(0x1257);
    address constant STRANGER = address(0xBAD);

    ProofRegistry registry;
    SSTORE2Store store;

    function setUp() public {
        registry = new ProofRegistry();
        store = new SSTORE2Store();
    }

    /// Writes `lengths.length` chunks of the given lengths; returns the pointers and the whole packet.
    function _write(uint256[] memory lengths) internal returns (address[] memory ptrs, bytes memory packet) {
        bytes[] memory chunks = new bytes[](lengths.length);
        for (uint256 i; i < lengths.length; ++i) {
            chunks[i] = new bytes(lengths[i]);
            for (uint256 j; j < lengths[i]; ++j) {
                chunks[i][j] = bytes1(uint8(i + j));
            }
            packet = bytes.concat(packet, chunks[i]);
        }
        ptrs = store.write(ID, 0, chunks);
    }

    function _lengths(uint256 a, uint256 b) internal pure returns (uint256[] memory l) {
        l = new uint256[](2);
        l[0] = a;
        l[1] = b;
    }

    function test_register_and_get() public {
        (address[] memory ptrs, bytes memory packet) = _write(_lengths(300, 45));
        bytes32 digest = sha256(packet);
        vm.roll(42);
        vm.expectEmit(true, true, false, true, address(registry));
        emit IProofRegistry.Registered(INSTITUTION, ID, digest, 345, 2);
        vm.prank(INSTITUTION);
        registry.register(ID, address(store), digest, 345, ptrs);

        IProofRegistry.Record memory r = registry.get(INSTITUTION, ID);
        assertEq(r.createdAt, 42);
        assertEq(r.totalLength, 345);
        assertEq(r.packetSha256, digest);
        assertEq(r.store, address(store));
        assertEq(r.pointers.length, 2);
        assertEq(r.pointers[0], ptrs[0]);
        assertEq(r.pointers[1], ptrs[1]);
    }

    function test_records_are_write_once() public {
        (address[] memory ptrs,) = _write(_lengths(10, 10));
        vm.startPrank(INSTITUTION);
        registry.register(ID, address(store), bytes32(uint256(1)), 20, ptrs);
        vm.expectRevert(IProofRegistry.AlreadyRegistered.selector);
        registry.register(ID, address(store), bytes32(uint256(2)), 20, ptrs);
        vm.stopPrank();
        assertEq(registry.get(INSTITUTION, ID).packetSha256, bytes32(uint256(1)));
    }

    function test_a_stranger_registering_first_does_not_block_the_institution() public {
        (address[] memory ptrs,) = _write(_lengths(10, 10));
        vm.prank(STRANGER);
        registry.register(ID, address(store), bytes32(uint256(666)), 20, ptrs);
        vm.prank(INSTITUTION);
        registry.register(ID, address(store), bytes32(uint256(1)), 20, ptrs);
        assertEq(registry.get(INSTITUTION, ID).packetSha256, bytes32(uint256(1)));
        assertEq(registry.get(STRANGER, ID).packetSha256, bytes32(uint256(666)));
    }

    function test_length_must_match_the_pointers() public {
        (address[] memory ptrs,) = _write(_lengths(10, 10));
        vm.expectRevert(IProofRegistry.LengthMismatch.selector);
        registry.register(ID, address(store), bytes32(0), 21, ptrs);
        vm.expectRevert(IProofRegistry.LengthMismatch.selector);
        registry.register(ID, address(store), bytes32(0), 19, ptrs);
    }

    function test_a_pointer_without_code_is_refused() public {
        (address[] memory ptrs,) = _write(_lengths(10, 10));
        ptrs[1] = address(0xBEEF);
        vm.expectRevert(IProofRegistry.LengthMismatch.selector);
        registry.register(ID, address(store), bytes32(0), 20, ptrs);
    }

    function test_empty_records_are_refused() public {
        address[] memory none = new address[](0);
        vm.expectRevert(IProofRegistry.EmptyRecord.selector);
        registry.register(ID, address(store), bytes32(0), 0, none);
    }

    function test_unknown_record_is_all_zero() public view {
        IProofRegistry.Record memory r = registry.get(INSTITUTION, ID);
        assertEq(r.createdAt, 0);
        assertEq(r.pointers.length, 0);
    }
}
