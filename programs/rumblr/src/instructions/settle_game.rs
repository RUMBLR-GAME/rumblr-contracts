use anchor_lang::prelude::*;
use crate::state::*;
use crate::errors::RumblrError;

#[derive(Accounts)]
pub struct SettleGame<'info> {
    #[account(
        mut,
        seeds = [b"game", game.id.to_le_bytes().as_ref()],
        bump = game.bump,
        constraint = game.status == GameStatus::Finished @ RumblrError::GameNotFinished,
    )]
    pub game: Account<'info, Game>,

    /// CHECK: PDA vault holding remaining game pot
    #[account(
        mut,
        seeds = [b"vault", game.id.to_le_bytes().as_ref()],
        bump = game.vault_bump,
    )]
    pub vault: AccountInfo<'info>,

    /// CHECK: Must match game.winner
    #[account(
        mut,
        constraint = winner.key() == game.winner @ RumblrError::NotWinner,
    )]
    pub winner: AccountInfo<'info>,

    /// Permissionless crank — anyone can settle
    pub crank: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<SettleGame>) -> Result<()> {
    let game = &mut ctx.accounts.game;

    // Winner gets: game_pot - jeet_paid_out = whatever is left in the vault
    // The 10% jackpot and 2% platform were already deducted at game start
    let winner_amount = game.game_pot
        .checked_sub(game.jeet_paid_out).ok_or(RumblrError::Overflow)?;

    // Safety: cap at actual vault balance
    let vault_lamports = ctx.accounts.vault.lamports();
    let winner_amount = winner_amount.min(vault_lamports);

    // Instant payout via invoke_signed — no claim needed
    if winner_amount > 0 {
        let game_id_bytes = game.id.to_le_bytes();
        let vault_bump = game.vault_bump;
        let vault_seeds: &[&[u8]] = &[
            b"vault",
            game_id_bytes.as_ref(),
            &[vault_bump],
        ];
        let vault_signer = &[vault_seeds];

        anchor_lang::system_program::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.system_program.to_account_info(),
                anchor_lang::system_program::Transfer {
                    from: ctx.accounts.vault.to_account_info(),
                    to: ctx.accounts.winner.to_account_info(),
                },
                vault_signer,
            ),
            winner_amount,
        )?;
    }

    // Mark as settled
    game.status = GameStatus::Settled;

    msg!(
        "Game {} settled! Winner {} received {} lamports. Total pot was {}. Jeets: {}.",
        game.id, game.winner, winner_amount, game.total_pot, game.jeet_paid_out
    );
    Ok(())
}
