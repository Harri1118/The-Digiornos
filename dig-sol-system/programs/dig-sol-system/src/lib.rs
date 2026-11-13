use anchor_lang::prelude::*;

declare_id!("7MPSLTmg9P1QtKPxDxSp8SbKGanJ5HQFjiutKWhtUcoB");

#[program]
pub mod dig_sol_system {
    use super::*;


    pub fn initialize_program(ctx: Context<Initialize>) -> Result<()> {
        msg!("Greetings from: {:?}", ctx.program_id);
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Initialize {}
