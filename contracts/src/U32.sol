// SPDX-License-Identifier: MIT OR Apache-2.0
pragma solidity 0.8.39;

/// @title U32
/// @notice Checked conversion to uint32. Solidity's explicit casts truncate silently (checked arithmetic does
///         not cover them), so every count and index the contracts store or emit as uint32 goes through here.
library U32 {
    /// @notice The value does not fit in 32 bits.
    error U32Overflow();

    function from(uint256 x) internal pure returns (uint32) {
        if (x > type(uint32).max) revert U32Overflow();
        // forge-lint: disable-next-line(unsafe-typecast)
        return uint32(x); // fits: checked on the line above
    }
}
