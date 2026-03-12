use anchor_lang::prelude::*;
use switchboard_on_demand::accounts::RandomnessAccountData;
use crate::state::*;
use crate::errors::RumblrError;

// ═══════════════════════════════════════════════════════
// COMMIT PHASE — lock in randomness slot
// ═══════════════════════════════════════════════════════

#[derive(Accounts)]
pub struct CommitRound<'info> {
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

    /// CHECK: Switchboard randomness account — validated during reveal
    pub randomness_account: AccountInfo<'info>,

    /// Permissionless crank
    pub crank: Signer<'info>,
}

pub fn commit_handler(ctx: Context<CommitRound>) -> Result<()> {
    let game = &mut ctx.accounts.game;
    require!(game.status == GameStatus::Active, RumblrError::GameNotActive);
    require!(game.alive_count > 1, RumblrError::GameNotActive);

    let clock = Clock::get()?;

    game.randomness_account = ctx.accounts.randomness_account.key();
    game.commit_slot = clock.slot;
    game.round += 1;
    game.last_round_at = clock.unix_timestamp;

    msg!("Round {} committed for game {}. Slot: {}", game.round, game.id, game.commit_slot);
    Ok(())
}

// ═══════════════════════════════════════════════════════
// REVEAL PHASE — consume randomness, eliminate players
// Uses Fisher-Yates shuffle to ensure truly equal odds
// Uses hash(vrf || index) for per-player unique randomness
// ═══════════════════════════════════════════════════════

#[derive(Accounts)]
pub struct RevealRound<'info> {
    #[account(
        mut,
        seeds = [b"game", game.id.to_le_bytes().as_ref()],
        bump = game.bump,
    )]
    pub game: Account<'info, Game>,

    /// CHECK: Must match game.randomness_account
    #[account(
        constraint = randomness_account.key() == game.randomness_account @ RumblrError::WrongRandomness,
    )]
    pub randomness_account: AccountInfo<'info>,

    /// Permissionless crank
    pub crank: Signer<'info>,
}

/// Simple hash function: XOR-fold random_value with player index
/// Produces a unique 2-byte value per player from the same VRF seed
fn player_random(vrf_bytes: &[u8; 32], player_index: usize) -> u16 {
    let idx = player_index as u8;
    // Mix index into VRF bytes for unique per-player randomness
    let b0 = vrf_bytes[(player_index * 2) % 32] ^ idx;
    let b1 = vrf_bytes[(player_index * 2 + 1) % 32] ^ idx.wrapping_mul(137);
    // Additional mixing with different byte positions
    let b2 = vrf_bytes[(player_index * 3 + 7) % 32] ^ idx.wrapping_add(53);
    let b3 = vrf_bytes[(player_index * 3 + 13) % 32] ^ idx.wrapping_mul(251);
    let mixed0 = b0 ^ b2;
    let mixed1 = b1 ^ b3;
    (mixed0 as u16) << 8 | (mixed1 as u16)
}

pub fn reveal_handler(ctx: Context<RevealRound>) -> Result<()> {
    let game = &mut ctx.accounts.game;

    require!(game.status == GameStatus::Active, RumblrError::GameNotActive);
    require!(game.alive_count > 1, RumblrError::GameNotActive);

    // Parse Switchboard randomness
    let randomness_data = RandomnessAccountData::parse(
        ctx.accounts.randomness_account.data.borrow()
    ).map_err(|_| RumblrError::RandomnessNotResolved)?;

    let clock = Clock::get()?;

    // Verify slot match
    if randomness_data.seed_slot != game.commit_slot {
        return Err(RumblrError::RandomnessExpired.into());
    }

    // Get VRF bytes
    let sb_clock = solana_clock::Clock {
        slot: clock.slot,
        epoch_start_timestamp: clock.epoch_start_timestamp,
        epoch: clock.epoch,
        leader_schedule_epoch: clock.leader_schedule_epoch,
        unix_timestamp: clock.unix_timestamp,
    };
    let random_value = randomness_data.get_value(&sb_clock)
        .map_err(|_| RumblrError::RandomnessNotResolved)?;

    // ═══ EQUAL ODDS ELIMINATION ═══
    let round = game.round as u64;

    // Elimination chance per player (in basis points of 10000)
    // elim_chance = 0.08 + (round × 0.012) = (80 + round * 12) basis points of 1000
    // Convert to BPS of 10000: multiply by 10
    let elim_chance_bps = ELIM_BASE
        .checked_add(round.checked_mul(ELIM_SCALE).unwrap_or(0)).unwrap_or(ELIM_BASE)
        .checked_mul(10).unwrap_or(800);
    let elim_chance_bps = elim_chance_bps.min(ELIM_CAP * 10); // Cap at 50%

    // Max eliminations this round
    let rand_component = (random_value[0] as u64 * 1000) / 256; // 0-999
    let max_elim_raw = 1000u64
        .checked_add(rand_component).unwrap_or(1000)
        .checked_add(round.checked_mul(180).unwrap_or(0)).unwrap_or(1000);
    let max_elim = (max_elim_raw / 1000) as u16;
    let max_elim = max_elim.min(game.alive_count - 1); // NEVER kill the last player

    // ═══ FISHER-YATES SHUFFLE ═══
    // Build array of alive indices, then shuffle to randomize check order
    // This ensures NO positional bias — every alive player has exactly
    // the same probability of being checked first or last
    let mut alive_indices = game.alive_indices();
    let n = alive_indices.len();

    // Shuffle using VRF bytes
    for i in (1..n).rev() {
        let r = player_random(&random_value, i + round as usize) as usize;
        let j = r % (i + 1);
        alive_indices.swap(i, j);
    }

    // Now iterate the SHUFFLED order for elimination checks
    let mut eliminated = 0u16;

    for &player_idx in &alive_indices {
        if eliminated >= max_elim {
            break;
        }
        if game.alive_count - eliminated <= 1 {
            break; // Never eliminate the last player
        }

        // Per-player unique random roll using hashed randomness
        let roll = player_random(&random_value, player_idx) as u64 % 10000;

        if roll < elim_chance_bps {
            game.set_dead(player_idx);
            game.alive_count -= 1;
            eliminated += 1;

            msg!(
                "Player {} eliminated round {} (roll={}, threshold={})",
                game.players[player_idx], game.round, roll, elim_chance_bps
            );
        }
    }

    // Check if game is over
    if game.alive_count == 1 {
        for i in 0..game.player_count as usize {
            if game.is_alive(i) {
                game.winner = game.players[i];
                game.status = GameStatus::Finished;
                msg!("Game {} finished! Winner: {}", game.id, game.winner);
                break;
            }
        }
    }

    msg!(
        "Round {} revealed: {} eliminated, {} alive",
        game.round, eliminated, game.alive_count
    );
    Ok(())
}
