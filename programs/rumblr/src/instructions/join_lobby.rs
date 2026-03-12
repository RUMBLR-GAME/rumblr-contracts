use anchor_lang::prelude::*;
use anchor_lang::system_program;
use crate::state::*;
use crate::errors::RumblrError;

#[derive(Accounts)]
pub struct JoinLobby<'info> {
    #[account(
        seeds = [b"config"],
        bump = config.bump,
        constraint = !config.paused @ RumblrError::Paused,
    )]
    pub config: Account<'info, GameConfig>,

    #[account(
        mut,
        seeds = [b"game", game.id.to_le_bytes().as_ref()],
        bump = game.bump,
    )]
    pub game: Account<'info, Game>,

    /// CHECK: PDA vault — SOL goes here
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

pub fn handler(ctx: Context<JoinLobby>) -> Result<()> {
    let game = &mut ctx.accounts.game;
    let clock = Clock::get()?;

    require!(game.status == GameStatus::Lobby, RumblrError::LobbyNotOpen);
    require!((game.player_count as usize) < MAX_PLAYERS, RumblrError::LobbyFull);

    // Check lobby hasn't timed out
    if clock.unix_timestamp - game.created_at > LOBBY_TIMEOUT_SECS && game.player_count < MIN_PLAYERS as u16 {
        // Auto-cancel stale empty lobbies (but if enough players, let them join)
        game.status = GameStatus::Cancelled;
        return Err(RumblrError::LobbyTimedOut.into());
    }

    // Check not already joined
    let player_key = ctx.accounts.player.key();
    require!(
        !game.players.contains(&player_key),
        RumblrError::AlreadyJoined
    );

    // Transfer exact buy-in to vault PDA via CPI
    system_program::transfer(
        CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            system_program::Transfer {
                from: ctx.accounts.player.to_account_info(),
                to: ctx.accounts.vault.to_account_info(),
            },
        ),
        game.buy_in,
    )?;

    // Add player + set alive bit
    let idx = game.player_count as usize;
    game.players.push(player_key);
    let byte_idx = idx / 8;
    let bit_idx = idx % 8;
    game.alive_bitmap[byte_idx] |= 1 << bit_idx;

    game.player_count += 1;
    game.alive_count += 1;
    game.total_pot = game.total_pot
        .checked_add(game.buy_in).ok_or(RumblrError::Overflow)?;

    // Check if player has an active referral (passed as remaining account)
    if ctx.remaining_accounts.len() > 0 {
        let referral_info = &ctx.remaining_accounts[0];
        let (expected_pda, _) = Pubkey::find_program_address(
            &[b"referral", player_key.as_ref()],
            ctx.program_id,
        );
        if referral_info.key() == expected_pda && referral_info.data_len() > 0 {
            game.referred_count = game.referred_count.saturating_add(1);
        }
    }

    msg!(
        "Player {} joined game {}. {}/{} players. Pot: {}",
        player_key, game.id, game.player_count, MAX_PLAYERS, game.total_pot
    );
    Ok(())
}
