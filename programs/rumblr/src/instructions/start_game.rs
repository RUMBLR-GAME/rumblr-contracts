use anchor_lang::prelude::*;
use crate::state::*;
use crate::errors::RumblrError;

#[derive(Accounts)]
pub struct StartGame<'info> {
    #[account(
        mut,
        seeds = [b"config"],
        bump = config.bump,
    )]
    pub config: Account<'info, GameConfig>,

    #[account(
        mut,
        seeds = [b"game", game.id.to_le_bytes().as_ref()],
        bump = game.bump,
    )]
    pub game: Account<'info, Game>,

    /// CHECK: Game vault holding all buy-ins
    #[account(
        mut,
        seeds = [b"vault", game.id.to_le_bytes().as_ref()],
        bump = game.vault_bump,
    )]
    pub vault: AccountInfo<'info>,

    /// CHECK: Jackpot vault PDA
    #[account(
        mut,
        seeds = [b"jackpot_vault"],
        bump = config.jackpot_vault_bump,
    )]
    pub jackpot_vault: AccountInfo<'info>,

    /// CHECK: Platform wallet from config
    #[account(
        mut,
        constraint = platform_wallet.key() == config.platform_wallet @ RumblrError::Unauthorized,
    )]
    pub platform_wallet: AccountInfo<'info>,

    /// CHECK: Referral pool PDA
    #[account(
        mut,
        seeds = [b"ref_pool"],
        bump = config.ref_pool_bump,
    )]
    pub ref_pool: AccountInfo<'info>,

    /// Permissionless crank
    pub crank: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<StartGame>) -> Result<()> {
    let game = &mut ctx.accounts.game;
    let config = &mut ctx.accounts.config;

    require!(game.status == GameStatus::Lobby, RumblrError::LobbyNotOpen);
    require!(
        game.player_count as usize >= MIN_PLAYERS,
        RumblrError::NotEnoughPlayers
    );

    let clock = Clock::get()?;

    // ═══ UPFRONT DEDUCTIONS ═══
    // Calculate splits from total_pot BEFORE gameplay
    let jackpot_amount = game.total_pot
        .checked_mul(JACKPOT_BPS).ok_or(RumblrError::Overflow)?
        .checked_div(BPS_DENOM).ok_or(RumblrError::DivByZero)?;
    let full_platform_amount = game.total_pot
        .checked_mul(PLATFORM_BPS).ok_or(RumblrError::Overflow)?
        .checked_div(BPS_DENOM).ok_or(RumblrError::DivByZero)?;

    // Split platform fee: referred players' 1% goes to ref_pool
    let referral_pool_amount = if game.referred_count > 0 {
        game.buy_in
            .checked_mul(REFERRAL_BPS).ok_or(RumblrError::Overflow)?
            .checked_div(BPS_DENOM).ok_or(RumblrError::DivByZero)?
            .checked_mul(game.referred_count as u64).ok_or(RumblrError::Overflow)?
    } else { 0 };

    // Cap referral amount at full platform amount (safety)
    let referral_pool_amount = referral_pool_amount.min(full_platform_amount);
    let platform_amount = full_platform_amount
        .checked_sub(referral_pool_amount).ok_or(RumblrError::Overflow)?;

    let game_pot = game.total_pot
        .checked_sub(jackpot_amount).ok_or(RumblrError::Overflow)?
        .checked_sub(full_platform_amount).ok_or(RumblrError::Overflow)?;

    // Transfer 10% to jackpot vault via invoke_signed
    let game_id_bytes = game.id.to_le_bytes();
    let vault_bump = game.vault_bump;
    let vault_seeds: &[&[u8]] = &[
        b"vault",
        game_id_bytes.as_ref(),
        &[vault_bump],
    ];
    let vault_signer = &[vault_seeds];

    // Verify vault has enough lamports
    let vault_lamports = ctx.accounts.vault.lamports();
    require!(
        vault_lamports >= jackpot_amount + platform_amount + referral_pool_amount,
        RumblrError::InsufficientPot
    );

    // Transfer jackpot share via CPI
    anchor_lang::system_program::transfer(
        CpiContext::new_with_signer(
            ctx.accounts.system_program.to_account_info(),
            anchor_lang::system_program::Transfer {
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.jackpot_vault.to_account_info(),
            },
            vault_signer,
        ),
        jackpot_amount,
    )?;

    // Transfer platform share via CPI
    anchor_lang::system_program::transfer(
        CpiContext::new_with_signer(
            ctx.accounts.system_program.to_account_info(),
            anchor_lang::system_program::Transfer {
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.platform_wallet.to_account_info(),
            },
            vault_signer,
        ),
        platform_amount,
    )?;

    // Transfer referral pool share via CPI (if any referred players)
    if referral_pool_amount > 0 {
        anchor_lang::system_program::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.system_program.to_account_info(),
                anchor_lang::system_program::Transfer {
                    from: ctx.accounts.vault.to_account_info(),
                    to: ctx.accounts.ref_pool.to_account_info(),
                },
                vault_signer,
            ),
            referral_pool_amount,
        )?;
    }

    // Store deduction records
    game.jackpot_deducted = jackpot_amount;
    game.platform_deducted = platform_amount;
    game.referral_pool_deducted = referral_pool_amount;
    game.game_pot = game_pot;
    game.jeet_paid_out = 0;

    // Update config
    config.jackpot_pool = config.jackpot_pool
        .checked_add(jackpot_amount).ok_or(RumblrError::Overflow)?;
    config.total_volume = config.total_volume
        .checked_add(game.total_pot).ok_or(RumblrError::Overflow)?;
    config.total_games = config.total_games
        .checked_add(1).ok_or(RumblrError::Overflow)?;

    // Activate game
    game.status = GameStatus::Active;
    game.started_at = clock.unix_timestamp;
    game.last_round_at = clock.unix_timestamp;
    game.round = 0;

    msg!(
        "Game {} started! {} players. Total: {}. Jackpot: {}. Platform: {}. Ref pool: {}. Game pot: {}",
        game.id, game.player_count, game.total_pot,
        jackpot_amount, platform_amount, referral_pool_amount, game_pot
    );
    Ok(())
}
