// SPDX-License-Identifier: MIT OR Apache-2.0

//! `aggregator preflight`: what a Sepolia run would find, before the owner is asked (scripts/e2e --sepolia): the
//! wallet's address and balance, the contracts, the price now. Read-only: nothing is sent, and only public facts
//! are printed. An error names the first thing that would stop the run after its proofs were already computed.

use std::io::Write;

use zkv_chain::alloy::providers::Provider;
use zkv_chain::{Chain, Contracts, Settings, units};
use zkv_core::profile::EthProfile;

use crate::chain_cmd::Paths;

/// Checks the Sepolia account and contracts of `settings`; `need_wei` is what the run is estimated to cost.
pub async fn sepolia(
    settings: &Settings,
    paths: &Paths,
    need_wei: u128,
    out: &mut dyn Write,
) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let err = |e: zkv_chain::Error| e.to_string();
    let eth = |wei: u128| units::format(wei, units::ETH);
    let gwei = |wei: u128| units::format(wei, units::GWEI);
    let target = settings.target(EthProfile::Sepolia).map_err(err)?;
    if target.signer.is_none() {
        return Err("no Sepolia wallet: enter its key with make setup-ui".into());
    }
    let chain = Chain::connect(&target).await.map_err(err)?;
    let sender = chain.sender().map_err(err)?;
    let balance = chain
        .provider()
        .get_balance(sender)
        .await
        .map_err(|_| "the wallet's balance could not be read")?;
    let balance = u128::try_from(balance).unwrap_or(u128::MAX);
    writeln!(out, "wallet:    {sender}, {} SepoliaETH", eth(balance)).map_err(io)?;

    let deployed = match Contracts::load(
        &paths.deployments,
        target.chain_id,
        settings.address_overrides,
    ) {
        Ok(c) => c.check_code(&chain).await.map(|()| c),
        Err(e) => Err(e),
    };
    let contracts = deployed.map_err(|e| {
        format!(
            "the contracts are not on Sepolia ({e}): make deploy-contracts ARGS=\"--network sepolia\""
        )
    })?;
    writeln!(out, "contracts: deployed, block {}", contracts.from_block).map_err(io)?;

    let price = chain.fees().await.map_err(err)?.price_wei;
    writeln!(
        out,
        "gas price: {} gwei now (cap {} gwei)",
        gwei(price),
        gwei(settings.sepolia_max_fee_wei)
    )
    .map_err(io)?;
    if price > settings.sepolia_max_fee_wei {
        return Err("the gas price is above the cap now (SEPOLIA_MAX_GAS_GWEI)".into());
    }
    let waiting = chain.waiting_transactions().await.map_err(err)?;
    if waiting > 0 {
        return Err(format!(
            "{waiting} transactions of the wallet still wait to be mined; try again after they are"
        ));
    }
    if balance < need_wei.max(1) {
        return Err(format!(
            "the wallet holds {} SepoliaETH, the run needs about {}",
            eth(balance),
            eth(need_wei)
        ));
    }
    Ok(())
}
