use anchor_lang::prelude::*;

pub mod errors;
pub mod instructions;
pub mod state;

use instructions::*;

declare_id!("Awn4wkZLv6dbru2waxBKqB8U4snSwM6nXgNwGEvUHyKP");

#[program]
pub mod rumblr {
    use super::*;

    /// Initialize global config — called once by admin
    pub fn initialize(ctx: Context<Initialize>) -> Result<()> {
        instructions::initialize::handler(ctx)
    }

    /// Create a new game lobby (admin/crank only)
    pub fn create_lobby(ctx: Context<CreateLobby>, game_id: u64, tier_index: u8) -> Result<()> {
        instructions::create_lobby::handler(ctx, game_id, tier_index)
    }

    /// Player joins a lobby — pays exact buy-in
    pub fn join_lobby(ctx: Context<JoinLobby>) -> Result<()> {
        instructions::join_lobby::handler(ctx)
    }

    /// Start game — deducts 10% jackpot + 2% platform UPFRONT
    pub fn start_game(ctx: Context<StartGame>) -> Result<()> {
        instructions::start_game::handler(ctx)
    }

    /// Commit randomness for next elimination round
    pub fn commit_round(ctx: Context<CommitRound>) -> Result<()> {
        instructions::process_round::commit_handler(ctx)
    }

    /// Reveal randomness — Fisher-Yates shuffle elimination
    pub fn reveal_round(ctx: Context<RevealRound>) -> Result<()> {
        instructions::process_round::reveal_handler(ctx)
    }

    /// Player jeets (cash out) during active game
    pub fn cash_out(ctx: Context<CashOut>) -> Result<()> {
        instructions::cash_out::handler(ctx)
    }

    /// Settle finished game — instant payout to winner
    pub fn settle_game(ctx: Context<SettleGame>) -> Result<()> {
        instructions::settle_game::handler(ctx)
    }

    /// Add jackpot tickets (crank/admin only)
    pub fn add_jackpot_tickets(ctx: Context<AddJackpotTickets>, tickets: u64) -> Result<()> {
        instructions::jackpot::add_tickets_handler(ctx, tickets)
    }

    /// Commit daily jackpot draw randomness
    pub fn commit_jackpot_draw(ctx: Context<CommitJackpotDraw>) -> Result<()> {
        instructions::jackpot::commit_jackpot_handler(ctx)
    }

    /// Reveal jackpot draw — on-chain verified winner, instant payout
    pub fn reveal_jackpot_draw(ctx: Context<RevealJackpotDraw>) -> Result<()> {
        instructions::jackpot::reveal_jackpot_handler(ctx)
    }

    /// Claim refund if game times out
    pub fn claim_refund(ctx: Context<ClaimRefund>) -> Result<()> {
        instructions::refund::refund_handler(ctx)
    }


    /// Player registers who referred them (one-time)
    pub fn register_referral(ctx: Context<RegisterReferral>) -> Result<()> {
        instructions::referral::register_handler(ctx)
    }

    /// Process referral payout for a player in a game (crank)
    pub fn process_referral(ctx: Context<ProcessReferral>) -> Result<()> {
        instructions::process_referrals::process_referral_handler(ctx)
    }

    /// Referrer claims accumulated earnings
    pub fn claim_referral_earnings(ctx: Context<ClaimReferralEarnings>) -> Result<()> {
        instructions::referral::claim_handler(ctx)
    }

    /// Emergency pause/unpause (admin only)
    pub fn set_pause(ctx: Context<SetPause>, paused: bool) -> Result<()> {
        instructions::pause::pause_handler(ctx, paused)
    }
}
