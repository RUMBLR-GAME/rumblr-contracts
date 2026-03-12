use anchor_lang::prelude::*;
use crate::state::*;
use crate::errors::RumblrError;

#[derive(Accounts)]
pub struct SetPause<'info> {
    #[account(
        mut,
        seeds = [b"config"],
        bump = config.bump,
        constraint = admin.key() == config.admin @ RumblrError::Unauthorized,
    )]
    pub config: Account<'info, GameConfig>,

    pub admin: Signer<'info>,
}

pub fn pause_handler(ctx: Context<SetPause>, paused: bool) -> Result<()> {
    ctx.accounts.config.paused = paused;
    msg!("Protocol paused: {}", paused);
    Ok(())
}
