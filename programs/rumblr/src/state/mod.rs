use anchor_lang::prelude::*;

// ═══════════════════════════════════════════════════════
// CONSTANTS — All immutable. All on-chain. All verifiable.
// ═══════════════════════════════════════════════════════

/// Valid buy-in tiers in lamports
pub const TIERS: [u64; 6] = [
    10_000_000,    // 0.01 SOL
    50_000_000,    // 0.05 SOL
    100_000_000,   // 0.10 SOL
    500_000_000,   // 0.50 SOL
    1_000_000_000, // 1.00 SOL
    5_000_000_000, // 5.00 SOL
];

pub const MAX_PLAYERS: usize = 100;   // Reduced from 200 — saves rent, still plenty
pub const MIN_PLAYERS: usize = 5;

/// Revenue splits — deducted UPFRONT before gameplay
pub const JACKPOT_BPS: u64 = 1000;   // 10% to daily jackpot
pub const PLATFORM_BPS: u64 = 200;   // 2% platform fee (1% if referred)
pub const REFERRAL_BPS: u64 = 100;   // 1% to referrer (from platform share)
pub const GAME_POT_BPS: u64 = 8800;  // 88% is the actual game pot
pub const BPS_DENOM: u64 = 10000;

/// Cash-out multiplier tiers (basis points of buy-in)
/// Based on percentage of players eliminated from the game
pub const CASHOUT_MULT: [(u64, u64); 5] = [
    (2000, 7500),   // <20% eliminated → 0.75x buy-in
    (4000, 9000),   // 20-40% → 0.90x
    (6000, 11000),  // 40-60% → 1.10x
    (8000, 15000),  // 60-80% → 1.50x
    (10000, 25000), // 80%+ → 2.50x
];

/// Timeouts
pub const LOBBY_TIMEOUT_SECS: i64 = 600;    // 10 min lobby timeout
pub const GAME_TIMEOUT_SECS: i64 = 3600;    // 1 hour game stall timeout
pub const ROUND_INTERVAL_SECS: i64 = 4;     // 4 seconds between rounds

/// Elimination formula constants (scaled by 1000 for integer math)
pub const ELIM_BASE: u64 = 80;    // 0.08 * 1000 = 80
pub const ELIM_SCALE: u64 = 12;   // 0.012 * 1000 = 12
pub const ELIM_CAP: u64 = 500;    // Max 50% chance per round

// ═══════════════════════════════════════════════════════
// ENUMS
// ═══════════════════════════════════════════════════════

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq)]
pub enum GameStatus {
    Lobby,     // Waiting for players
    Active,    // Elimination rounds
    Finished,  // Winner determined, ready to settle
    Settled,   // Funds distributed, game over
    Cancelled, // Timed out or refunded
}

// ═══════════════════════════════════════════════════════
// ACCOUNTS
// ═══════════════════════════════════════════════════════

/// Global config — singleton PDA, seeds = ["config"]
#[account]
pub struct GameConfig {
    pub admin: Pubkey,
    pub crank: Pubkey,              // Authorized crank wallet
    pub platform_wallet: Pubkey,    // 2% fee destination
    pub total_games: u64,
    pub total_volume: u64,          // Lifetime volume in lamports
    pub jackpot_pool: u64,          // Current jackpot accumulation (in jackpot_vault)
    pub jackpot_epoch: u64,         // Current day epoch (unix_ts / 86400)
    pub jackpot_tickets_total: u64, // Total tickets for current epoch
    pub jackpot_drawn: bool,        // Whether today's jackpot has been drawn
    pub paused: bool,               // Emergency pause
    pub bump: u8,
    pub jackpot_vault_bump: u8,
    pub ref_pool_bump: u8,
}

impl GameConfig {
    pub const SPACE: usize = 8 + 32 + 32 + 32 + 8 + 8 + 8 + 8 + 8 + 1 + 1 + 1 + 1 + 1;
}

/// Per-game state — seeds = ["game", game_id]
#[account]
pub struct Game {
    pub id: u64,
    pub tier_index: u8,
    pub buy_in: u64,                // Lamports per player
    pub status: GameStatus,
    pub player_count: u16,
    pub alive_count: u16,
    pub round: u16,
    pub total_pot: u64,             // Total collected (player_count * buy_in)
    pub game_pot: u64,              // 88% — what players compete for
    pub jackpot_deducted: u64,      // 10% sent to jackpot at start
    pub platform_deducted: u64,     // 2% sent to platform at start
    pub jeet_paid_out: u64,         // Running total of jeet payouts
    pub referred_count: u16,          // Players with active referrals
    pub referral_pool_deducted: u64,  // SOL sent to ref_pool at start
    pub created_at: i64,
    pub started_at: i64,
    pub last_round_at: i64,
    pub winner: Pubkey,
    pub randomness_account: Pubkey,
    pub commit_slot: u64,
    pub bump: u8,
    pub vault_bump: u8,
    // Player pubkeys (max 100 * 32 = 3200 bytes)
    pub players: Vec<Pubkey>,
    // Alive bitmap (max 13 bytes for 100 players)
    pub alive_bitmap: Vec<u8>,
}

impl Game {
    pub fn is_alive(&self, index: usize) -> bool {
        let byte_idx = index / 8;
        let bit_idx = index % 8;
        if byte_idx >= self.alive_bitmap.len() {
            return false;
        }
        (self.alive_bitmap[byte_idx] >> bit_idx) & 1 == 1
    }

    pub fn set_dead(&mut self, index: usize) {
        let byte_idx = index / 8;
        let bit_idx = index % 8;
        if byte_idx < self.alive_bitmap.len() {
            self.alive_bitmap[byte_idx] &= !(1 << bit_idx);
        }
    }

    pub fn player_index(&self, pubkey: &Pubkey) -> Option<usize> {
        self.players.iter().position(|p| p == pubkey)
    }

    /// Get list of indices of alive players
    pub fn alive_indices(&self) -> Vec<usize> {
        (0..self.player_count as usize)
            .filter(|&i| self.is_alive(i))
            .collect()
    }

    /// Calculate cash-out payout based on elimination percentage
    pub fn cashout_payout(&self) -> u64 {
        let eliminated_pct = ((self.player_count - self.alive_count) as u64)
            .checked_mul(BPS_DENOM)
            .unwrap_or(0)
            .checked_div(self.player_count as u64)
            .unwrap_or(0);

        let multiplier = CASHOUT_MULT
            .iter()
            .rev()
            .find(|&&(threshold, _)| eliminated_pct >= threshold)
            .map(|&(_, mult)| mult)
            .unwrap_or(CASHOUT_MULT[0].1);

        // Payout = buy_in * multiplier / 10000
        self.buy_in
            .checked_mul(multiplier)
            .unwrap_or(0)
            .checked_div(BPS_DENOM)
            .unwrap_or(0)
    }

    pub fn space(max_players: usize) -> usize {
        8 +     // discriminator
        8 +     // id
        1 +     // tier_index
        8 +     // buy_in
        1 +     // status
        2 +     // player_count
        2 +     // alive_count
        2 +     // round
        8 +     // total_pot
        8 +     // game_pot
        8 +     // jackpot_deducted
        8 +     // platform_deducted
        8 +     // jeet_paid_out
            2 +     // referred_count
            8 +     // referral_pool_deducted
        8 +     // created_at
        8 +     // started_at
        8 +     // last_round_at
        32 +    // winner
        32 +    // randomness_account
        8 +     // commit_slot
        1 +     // bump
        1 +     // vault_bump
        4 + (max_players * 32) +        // players vec
        4 + ((max_players + 7) / 8)     // alive_bitmap vec
    }
}

/// Jackpot ticket — per-player per-day
/// Seeds = ["ticket", player, epoch_bytes]
#[account]
pub struct JackpotTicket {
    pub owner: Pubkey,
    pub epoch: u64,
    pub tickets: u64,
    pub cumulative_start: u64,  // For on-chain winner verification
    pub bump: u8,
}

impl JackpotTicket {
    pub const SPACE: usize = 8 + 32 + 8 + 8 + 8 + 1;
}


/// Referral link — maps referee to referrer
/// Seeds = ["referral", referee]
#[account]
pub struct Referral {
    pub referrer: Pubkey,
    pub referee: Pubkey,
    pub total_volume: u64,
    pub total_earned: u64,
    pub total_claimed: u64,
    pub last_processed_game: u64,  // Prevents double-processing
    pub bump: u8,
}

impl Referral {
    pub const SPACE: usize = 8 + 32 + 32 + 8 + 8 + 8 + 8 + 1;
}
