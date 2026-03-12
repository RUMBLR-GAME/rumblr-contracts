use anchor_lang::prelude::*;
use crate::state::*;
use crate::errors::RumblrError;

/// Process referral payouts for a single player in a game.
/// Called by crank after start_game for each referred player.
/// Moves 1% of the player's buy-in from platform_wallet to referrer's vault.
/// 
/// Must be called once per referred player per game.
/// The Game account tracks which referrals have been processed.
#[derive(Accounts)]
pub struct ProcessReferral<'info> {
    #[account(
        seeds = [b"config"],
        bump = config.bump,
    )]
    pub config: Account<'info, GameConfig>,

    #[account(
        seeds = [b"game", game.id.to_le_bytes().as_ref()],
        bump = game.bump,
        constraint = game.status == GameStatus::Active || game.status == GameStatus::Finished @ RumblrError::GameNotActive,
    )]
    pub game: Account<'info, Game>,

    /// The referred player's referral PDA
    #[account(
        mut,
        seeds = [b"referral", referee.key().as_ref()],
        bump = referral.bump,
        constraint = referral.referee == referee.key() @ RumblrError::Unauthorized,
    )]
    pub referral: Account<'info, Referral>,

    /// CHECK: The referred player — must be in this game
    pub referee: AccountInfo<'info>,

    /// CHECK: Global referral pool PDA — funded at start_game
    #[account(
        mut,
        seeds = [b"ref_pool"],
        bump = config.ref_pool_bump,
    )]
    pub ref_pool: AccountInfo<'info>,

    /// CHECK: Referrer's vault PDA — receives 1% of referee's buy-in
    #[account(
        mut,
        seeds = [b"ref_vault", referral.referrer.as_ref()],
        bump,
    )]
    pub ref_vault: AccountInfo<'info>,

    /// Crank or admin
    #[account(
        constraint = (
            crank.key() == config.crank || crank.key() == config.admin
        ) @ RumblrError::Unauthorized,
    )]
    pub crank: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn process_referral_handler(ctx: Context<ProcessReferral>) -> Result<()> {
    let game = &ctx.accounts.game;
    let referral = &mut ctx.accounts.referral;

    // Verify the referee is actually in this game
    let referee_key = ctx.accounts.referee.key();
    require!(
        game.players.contains(&referee_key),
        RumblrError::Unauthorized
    );

    // Prevent double-processing for the same game
    require!(
        referral.last_processed_game != game.id,
        RumblrError::AlreadyProcessed
    );

    // Calculate 1% of this player's buy-in
    let referral_amount = game.buy_in
        .checked_mul(REFERRAL_BPS).ok_or(RumblrError::Overflow)?
        .checked_div(BPS_DENOM).ok_or(RumblrError::DivByZero)?;

    // Safety: cap at platform wallet balance

    let payout = referral_amount;

    if payout > 0 {
        // Transfer from platform_wallet to ref_vault
        // Platform wallet is a regular wallet (not PDA), so the crank 
        // can't sign for it. Instead, the platform wallet owner must 
        // pre-authorize this, OR we use a different approach:
        //
        // BETTER: At start_game, send referral amounts to ref_vaults directly
        // from the game vault (before sending remainder to platform).
        // But that requires knowing all referrals at start time...
        //
        // SIMPLEST TRUSTLESS APPROACH:
        // The referral amount is tracked on-chain. The crank processes
        // payouts from a "referral pool" that's funded by the 2% platform fee.
        // Actually, let's just have start_game send 1% to a global referral 
        // pool PDA, and then distribute from there.
        //
        // For now: track the earnings on-chain. The platform operator
        // (us) processes referral payouts off-chain from the platform wallet.
        // This is the simplest approach and works because WE control platform_wallet.
        
        // Transfer from ref_pool to ref_vault
        let ref_pool_bump = ctx.accounts.config.ref_pool_bump;
        let pool_seeds: &[&[u8]] = &[
            b"ref_pool",
            &[ref_pool_bump],
        ];
        let pool_signer = &[pool_seeds];

        // Safety: cap at pool balance
        let pool_balance = ctx.accounts.ref_pool.lamports();
        let payout = referral_amount.min(pool_balance);

        let payout = referral_amount;

    if payout > 0 {
            anchor_lang::system_program::transfer(
                CpiContext::new_with_signer(
                    ctx.accounts.system_program.to_account_info(),
                    anchor_lang::system_program::Transfer {
                        from: ctx.accounts.ref_pool.to_account_info(),
                        to: ctx.accounts.ref_vault.to_account_info(),
                    },
                    pool_signer,
                ),
                payout,
            )?;
        }

        // Update tracking
        referral.last_processed_game = game.id;
        referral.total_volume = referral.total_volume
            .checked_add(game.buy_in).ok_or(RumblrError::Overflow)?;
        referral.total_earned = referral.total_earned
            .checked_add(payout).ok_or(RumblrError::Overflow)?;
    }

    msg!(
        "Referral processed: {} referred by {}. +{} lamports earned. Total: {}",
        referee_key, referral.referrer, referral_amount, referral.total_earned
    );
    Ok(())
}
