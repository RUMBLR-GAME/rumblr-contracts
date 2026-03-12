use anchor_lang::prelude::*;
use crate::state::*;
use crate::errors::RumblrError;

#[derive(Accounts)]
#[instruction(game_id: u64, tier_index: u8)]
pub struct CreateLobby<'info> {
    #[account(
        seeds = [b"config"],
        bump = config.bump,
        constraint = !config.paused @ RumblrError::Paused,
        // Only admin or crank can create lobbies (anti-spam)
        constraint = (
            creator.key() == config.admin || creator.key() == config.crank
        ) @ RumblrError::Unauthorized,
    )]
    pub config: Account<'info, GameConfig>,

    #[account(
        init,
        payer = creator,
        space = Game::space(MAX_PLAYERS),
        seeds = [b"game", game_id.to_le_bytes().as_ref()],
        bump,
    )]
    pub game: Account<'info, Game>,

    /// Game vault PDA — holds player buy-ins during gameplay
    /// CHECK: PDA validated by seeds
    #[account(
        seeds = [b"vault", game_id.to_le_bytes().as_ref()],
        bump,
    )]
    pub vault: AccountInfo<'info>,

    #[account(mut)]
    pub creator: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<CreateLobby>, game_id: u64, tier_index: u8) -> Result<()> {
    require!(
        (tier_index as usize) < TIERS.len(),
        RumblrError::InvalidTier
    );

    let clock = Clock::get()?;
    let game = &mut ctx.accounts.game;

    game.id = game_id;
    game.tier_index = tier_index;
    game.buy_in = TIERS[tier_index as usize];
    game.status = GameStatus::Lobby;
    game.player_count = 0;
    game.alive_count = 0;
    game.round = 0;
    game.total_pot = 0;
    game.game_pot = 0;
    game.jackpot_deducted = 0;
    game.platform_deducted = 0;
    game.jeet_paid_out = 0;
    game.referred_count = 0;
    game.referral_pool_deducted = 0;
    game.created_at = clock.unix_timestamp;
    game.started_at = 0;
    game.last_round_at = 0;
    game.winner = Pubkey::default();
    game.randomness_account = Pubkey::default();
    game.commit_slot = 0;
    game.bump = ctx.bumps.game;
    game.vault_bump = ctx.bumps.vault;
    game.players = Vec::with_capacity(MAX_PLAYERS);
    game.alive_bitmap = vec![0u8; (MAX_PLAYERS + 7) / 8];

    msg!("Lobby {} created: tier={}, buy_in={}", game_id, tier_index, game.buy_in);
    Ok(())
}
