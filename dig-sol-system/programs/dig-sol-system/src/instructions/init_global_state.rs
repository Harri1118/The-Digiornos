
#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct InitializeGlobalStateParams {

}


#[derive(Accounts)]
#[instruction(params: InitializeGlobalStateParams)]
pub struct InitializeGlobalState<'info>{
    #[account(
        init,
        payer = authority
        space = 8 + GlobalState::SIZE,
        seeds = [b"globalState"],
        owner = authority,
        bump

    )]
    pub GlobalState: Account<'info, GlobalState>
    #[account(mut)]
    pub authority: Signer<'info>,
}

pub fn handler(ctx: Context<InitializeGlobalState>, params: InitializeGlobalStateParams) -> Result<()>{
    let mut global_state = &mut ctx.GlobalState;
    global_state.max_stake = params.max_stake;
    global_stake.min_stake = params.min_stake;
    
    Ok(())
}