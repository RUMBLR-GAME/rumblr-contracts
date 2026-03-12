use anchor_lang::prelude::*;
use crate::state::*;
use crate::errors::RumblrError;

/// Refund mechanism — if game stalls, players can reclaim their buy-in
/// Works for:
/// - Lobby that never started (10 min timeout)
/// - Active game that stalled (1 hour no rounds)
#[derive(Accounts)]
pub struct ClaimRefund<'info> {
    #[account(
        mut,
        seeds = [b"game", game.id.to_le_bytes().as_ref()],
        bump = game.bump,
    )]
    pub game: Account<'info, Game>,

    /// CHECK: PDA vault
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

pub fn refund_handler(ctx: Context<ClaimRefund>) -> Result<()> {
    let game = &mut ctx.accounts.game;
    let player_key = ctx.accounts.player.key();
    let clock = Clock::get()?;

    // Verify player is in this game
    let player_idx = game.player_index(&player_key)
        .ok_or(RumblrError::PlayerNotAlive)?;

    // Must be alive (haven't already been eliminated or jeeted)
    require!(game.is_alive(player_idx), RumblrError::PlayerNotAlive);

    // Check timeout conditions
    let is_timed_out = match game.status {
        GameStatus::Lobby => {
            // Lobby timeout: 10 minutes without starting
            clock.unix_timestamp.saturating_sub(game.created_at) > LOBBY_TIMEOUT_SECS
        },
        GameStatus::Active => {
            // Game stall: 1 hour since last round
            clock.unix_timestamp.saturating_sub(game.last_round_at) > GAME_TIMEOUT_SECS
        },
        _ => false,
    };

    require!(is_timed_out, RumblrError::NotTimedOut);

    // Calculate refund amount
    let refund = match game.status {
        GameStatus::Lobby => {
            // Full refund in lobby — no deductions happened yet
            game.buy_in
        },
        GameStatus::Active => {
            // During active game, 10%+2% already deducted
            // Refund proportional share of remaining game_pot
            let remaining = game.game_pot
                .checked_sub(game.jeet_paid_out).unwrap_or(0);
            remaining
                .checked_div(game.alive_count as u64).unwrap_or(0)
        },
        _ => 0,
    };

    // Safety: cap at vault balance
    let vault_lamports = ctx.accounts.vault.lamports();
    let refund = refund.min(vault_lamports);

    if refund > 0 {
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
            refund,
        )?;
    }

    // Mark player as dead (refunded)
    game.set_dead(player_idx);
    game.alive_count -= 1;

    // If all players refunded or only 1 left, cancel the game
    if game.alive_count <= 1 {
        game.status = GameStatus::Cancelled;

        // If 1 player left, they get whatever remains
        if game.alive_count == 1 {
            let remaining = ctx.accounts.vault.lamports();
            if remaining > 0 {
                for i in 0..game.player_count as usize {
                    if game.is_alive(i) {
                        // Can't transfer to arbitrary account here without them being a signer
                        // So we set them as winner and let them call settle or claim
                        game.winner = game.players[i];
                        game.status = GameStatus::Finished;
                        break;
                    }
                }
            }
        }
    }

    msg!(
        "Refund: {} received {} lamports from game {}. Status: {:?}",
        player_key, refund, game.id,
        if game.status == GameStatus::Cancelled { "Cancelled" } else { "Active" }
    );
    Ok(())
}
