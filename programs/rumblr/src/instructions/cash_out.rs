use anchor_lang::prelude::*;
use crate::state::*;
use crate::errors::RumblrError;

#[derive(Accounts)]
pub struct CashOut<'info> {
    #[account(
        mut,
        seeds = [b"game", game.id.to_le_bytes().as_ref()],
        bump = game.bump,
    )]
    pub game: Account<'info, Game>,

    /// CHECK: PDA vault holding game funds
    #[account(
        mut,
        seeds = [b"vault", game.id.to_le_bytes().as_ref()],
        bump = game.vault_bump,
    )]
    pub vault: AccountInfo<'info>,

    #[account(mut)]
    pub player: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<CashOut>) -> Result<()> {
    let game = &mut ctx.accounts.game;
    let player_key = ctx.accounts.player.key();

    require!(game.status == GameStatus::Active, RumblrError::GameNotActive);
    require!(game.round >= 2, RumblrError::JeetTooEarly);

    let player_idx = game.player_index(&player_key)
        .ok_or(RumblrError::PlayerNotAlive)?;
    require!(game.is_alive(player_idx), RumblrError::PlayerNotAlive);

    // Calculate payout from buy-in * multiplier
    let payout = game.cashout_payout();

    // Cap payout at remaining game_pot minus jeet_paid_out
    let remaining = game.game_pot
        .checked_sub(game.jeet_paid_out).ok_or(RumblrError::Overflow)?;
    let payout = payout.min(remaining);

    // Safety: ensure vault has enough lamports
    let vault_lamports = ctx.accounts.vault.lamports();
    require!(vault_lamports >= payout, RumblrError::InsufficientPot);

    // Transfer from vault PDA to player via invoke_signed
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
                to: ctx.accounts.player.to_account_info(),
            },
            vault_signer,
        ),
        payout,
    )?;

    // Update game state
    game.set_dead(player_idx);
    game.alive_count -= 1;
    game.jeet_paid_out = game.jeet_paid_out
        .checked_add(payout).ok_or(RumblrError::Overflow)?;

    msg!(
        "JEET: {} cashed out {} lamports from game {}. {} alive.",
        player_key, payout, game.id, game.alive_count
    );

    // Check if only 1 player left
    if game.alive_count == 1 {
        for i in 0..game.player_count as usize {
            if game.is_alive(i) {
                game.winner = game.players[i];
                game.status = GameStatus::Finished;
                msg!("Game {} finished after jeet! Winner: {}", game.id, game.winner);
                break;
            }
        }
    }

    Ok(())
}
