use anchor_lang::prelude::*;
use crate::state::*;

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(
        init,
        payer = admin,
        space = GameConfig::SPACE,
        seeds = [b"config"],
        bump,
    )]
    pub config: Account<'info, GameConfig>,

    /// Jackpot vault PDA — program-owned, holds jackpot SOL
    /// CHECK: Created as PDA, validated by seeds
    #[account(
        mut,
        seeds = [b"jackpot_vault"],
        bump,
    )]
    pub jackpot_vault: AccountInfo<'info>,

    /// CHECK: Referral pool PDA
    #[account(
        mut,
        seeds = [b"ref_pool"],
        bump,
    )]
    pub ref_pool: AccountInfo<'info>,

    /// Platform wallet that receives 2% fees
    /// CHECK: Stored in config, validated on use
    pub platform_wallet: AccountInfo<'info>,

    /// Authorized crank wallet
    /// CHECK: Stored in config
    pub crank_wallet: AccountInfo<'info>,

    #[account(mut)]
    pub admin: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<Initialize>) -> Result<()> {
    let config = &mut ctx.accounts.config;
    config.admin = ctx.accounts.admin.key();
    config.crank = ctx.accounts.crank_wallet.key();
    config.platform_wallet = ctx.accounts.platform_wallet.key();
    config.total_games = 0;
    config.total_volume = 0;
    config.jackpot_pool = 0;
    config.jackpot_epoch = 0;
    config.jackpot_tickets_total = 0;
    config.jackpot_drawn = false;
    config.paused = false;
    config.bump = ctx.bumps.config;
    config.jackpot_vault_bump = ctx.bumps.jackpot_vault;
    config.ref_pool_bump = ctx.bumps.ref_pool;

    msg!("RUMBLR initialized. Admin: {}", config.admin);
    Ok(())
}
