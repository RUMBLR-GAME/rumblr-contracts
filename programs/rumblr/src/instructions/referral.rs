use anchor_lang::prelude::*;
use crate::state::*;
use crate::errors::RumblrError;

// ═══════════════════════════════════════════════════════
// REGISTER REFERRAL — player sets who referred them
// One-time, immutable. Cannot change referrer after set.
// ═══════════════════════════════════════════════════════

#[derive(Accounts)]
pub struct RegisterReferral<'info> {
    #[account(
        init,
        payer = referee,
        space = Referral::SPACE,
        seeds = [b"referral", referee.key().as_ref()],
        bump,
    )]
    pub referral: Account<'info, Referral>,

    /// CHECK: The person who referred. Cannot be self.
    pub referrer: AccountInfo<'info>,

    #[account(mut)]
    pub referee: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn register_handler(ctx: Context<RegisterReferral>) -> Result<()> {
    let referral = &mut ctx.accounts.referral;
    let referrer_key = ctx.accounts.referrer.key();
    let referee_key = ctx.accounts.referee.key();

    // Cannot refer yourself
    require!(referrer_key != referee_key, RumblrError::Unauthorized);

    referral.referrer = referrer_key;
    referral.referee = referee_key;
    referral.total_volume = 0;
    referral.total_earned = 0;
    referral.total_claimed = 0;
    referral.last_processed_game = 0;
    referral.bump = ctx.bumps.referral;

    msg!(
        "Referral registered: {} referred by {}",
        referee_key, referrer_key
    );
    Ok(())
}

// ═══════════════════════════════════════════════════════
// CLAIM REFERRAL EARNINGS — referrer withdraws accumulated 1%
// Paid from referral vault PDA
// ═══════════════════════════════════════════════════════

#[derive(Accounts)]
pub struct ClaimReferralEarnings<'info> {
    #[account(
        mut,
        seeds = [b"referral", referee.key().as_ref()],
        bump = referral.bump,
        constraint = referral.referrer == referrer.key() @ RumblrError::Unauthorized,
    )]
    pub referral: Account<'info, Referral>,

    /// CHECK: Referral vault PDA that holds accumulated earnings
    #[account(
        mut,
        seeds = [b"ref_vault", referrer.key().as_ref()],
        bump,
    )]
    pub ref_vault: AccountInfo<'info>,

    /// CHECK: The referee whose referral this is
    pub referee: AccountInfo<'info>,

    #[account(mut)]
    pub referrer: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn claim_handler(ctx: Context<ClaimReferralEarnings>) -> Result<()> {
    let referral = &mut ctx.accounts.referral;

    let claimable = referral.total_earned
        .checked_sub(referral.total_claimed).ok_or(RumblrError::Overflow)?;

    require!(claimable > 0, RumblrError::NothingToClaim);

    // Safety: cap at vault balance
    let vault_balance = ctx.accounts.ref_vault.lamports();
    let payout = claimable.min(vault_balance);

    if payout > 0 {
        let referrer_key = ctx.accounts.referrer.key();
        let ref_vault_bump = ctx.bumps.ref_vault;
        let vault_seeds: &[&[u8]] = &[
            b"ref_vault",
            referrer_key.as_ref(),
            &[ref_vault_bump],
        ];
        let signer = &[vault_seeds];

        anchor_lang::system_program::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.system_program.to_account_info(),
                anchor_lang::system_program::Transfer {
                    from: ctx.accounts.ref_vault.to_account_info(),
                    to: ctx.accounts.referrer.to_account_info(),
                },
                signer,
            ),
            payout,
        )?;
    }

    referral.total_claimed = referral.total_claimed
        .checked_add(payout).ok_or(RumblrError::Overflow)?;

    msg!(
        "Referral claimed: {} withdrew {} lamports. Total earned: {}, claimed: {}",
        ctx.accounts.referrer.key(), payout, referral.total_earned, referral.total_claimed
    );
    Ok(())
}
