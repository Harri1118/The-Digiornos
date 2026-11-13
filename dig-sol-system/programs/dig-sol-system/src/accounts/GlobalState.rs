
#[account]
#[derive(Default)]
pub struct GlobalState{
    pub owner_adderss: Pubkey,
    pub max_stake: u128,
    pub min_stake: u128,
    pub token_mint: Pubkey,
    pub games_played: u128,
    pub is_paused: bool
}

impl GlobalState{
    // pub const SIZE: usize = 32 * 4                                      // authority, arcium_program, hysol_mint, zec_mint
    //     + 32 * 2                                                        // commission_vault, reward_vault
    //     + 1 + 8                                                         // crank_reward_reserve_bump, crank_reimbursement_lamports
    //     + 2 + 8 + 8 + 1                                                 // slippage_bps, max/min_swap, claim_window
    //     + 8 + 8 + 8 + 4                                                 // current_epoch, last_finalized, pending_reward, total_users
    //     + 8                                                             // last_tracked_epoch
    //     + 1 + 1 + 32                                                    // arcium_size (u8), bump, approved_pool
    //     + 1                                                             // is_paused
    //     + 2 + 32 + 8; // max_price_impact_bps, host_fee_account, min_amount_out_floor

    /// Seeds for PDA derivation
    pub const SIZE: usize = 0;
    pub const SEEDS: &'static [u8] = b"globalState";
}