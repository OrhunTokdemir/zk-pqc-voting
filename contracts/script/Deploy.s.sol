// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

import {Script} from "forge-std/Script.sol";
import {VmSafe} from "forge-std/Vm.sol";
import {NullifierRegistry} from "../src/NullifierRegistry.sol";
import {ProofRegistry} from "../src/ProofRegistry.sol";
import {SSTORE2Store} from "../src/SSTORE2Store.sol";

/// @title Deploy
/// @notice Deploys the three contracts. Run it through `make deploy-contracts` (scripts/deploy-contracts.mjs),
///         which picks the network profile, checks the budget and the gas price cap, and asks for confirmation;
///         do not run `forge script` on it by hand against a real network.
/// @dev The signer comes from the environment, never from the command line: DEPLOYER_PRIVATE_KEY (Anvil's
///      public test key, or the Sepolia transaction wallet, put there by the wrapper) or, when it is unset, the
///      signer given to forge (a keystore or a Ledger for mainnet). On a real broadcast the addresses are
///      written to deployments/<chain id>.json under the names the election manifest uses.
contract Deploy is Script {
    function run() external returns (SSTORE2Store store, ProofRegistry registry, NullifierRegistry nullifiers) {
        uint256 key = vm.envOr("DEPLOYER_PRIVATE_KEY", uint256(0));
        if (key != 0) {
            vm.startBroadcast(key);
        } else {
            vm.startBroadcast();
        }
        store = new SSTORE2Store();
        registry = new ProofRegistry();
        nullifiers = new NullifierRegistry();
        vm.stopBroadcast();

        // A dry run (no --broadcast) only simulates: it must not leave a deployments file behind.
        if (vm.isContext(VmSafe.ForgeContext.ScriptBroadcast)) {
            // `block`: log searches (resuming a write, reading nullifier batches) start here; the contracts
            // are created in the blocks right after the one this simulation ran on.
            string memory o = "deployment";
            vm.serializeUint(o, "block", block.number);
            vm.serializeUint(o, "chain_id", block.chainid);
            vm.serializeAddress(o, "nullifier-registry", address(nullifiers));
            vm.serializeAddress(o, "proof-registry", address(registry));
            string memory json = vm.serializeAddress(o, "sstore2-store", address(store));
            vm.writeJson(json, string.concat("deployments/", vm.toString(block.chainid), ".json"));
        }
    }
}
