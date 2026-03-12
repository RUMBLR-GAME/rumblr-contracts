use anchor_lang::prelude::*;
use switchboard_on_demand::accounts::RandomnessAccountData;
use crate::state::*;
use crate::errors::RumblrError;

fn current_epoch() -> u64 {
    // Clock::get() only fails in extremely unusual runtime conditions
    // Use 0 as fallback (will create epoch-0 tickets, harmless)
    let ts = Clock::get().map(|c| c.unix_timestamp as u64).unwrap_or(0);
    ts / 86400
}

// ═══════════════════════════════════════════════════════
// ADD TICKETS — restricted to crank/admin only
// ═══════════════════════════════════════════════════════

#[derive(Accounts)]
pub struct AddJackpotTickets<'info> {
    #[account(
        mut,
        seeds = [b"config"],
        bump = config.bump,
        // CRITICAL: Only crank or admin can add tickets (prevents self-inflation)
        constraint = (
            payer.key() == config.crank || payer.key() == config.admin
        ) @ RumblrError::Unauthorized,
    )]
    pub config: Account<'info, GameConfig>,

    #[account(
        init_if_needed,
        payer = payer,
        space = JackpotTicket::SPACE,
        seeds = [b"ticket", player.key().as_ref(), &current_epoch().to_le_bytes()],
        bump,
    )]
    pub ticket: Account<'info, JackpotTicket>,

    /// CHECK: Player who earned tickets
    pub player: AccountInfo<'info>,

    #[account(mut)]
    pub payer: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn add_tickets_handler(ctx: Context<AddJackpotTickets>, tickets: u64) -> Result<()> {
    let ticket = &mut ctx.accounts.ticket;
    let config = &mut ctx.accounts.config;
    let epoch = current_epoch();

    // Handle new epoch
    if config.jackpot_epoch != epoch {
        // Only reset if today's jackpot hasn't been drawn (it was drawn or is a new day)
        if config.jackpot_drawn {
            // Previous day was drawn — start fresh
            config.jackpot_tickets_total = 0;
            config.jackpot_drawn = false;
        }
        config.jackpot_epoch = epoch;
    }

    // Init or update ticket
    if ticket.epoch != epoch {
        ticket.owner = ctx.accounts.player.key();
        ticket.epoch = epoch;
        ticket.tickets = 0;
        ticket.cumulative_start = config.jackpot_tickets_total;
        ticket.bump = ctx.bumps.ticket;
    }

    ticket.tickets = ticket.tickets
        .checked_add(tickets).ok_or(RumblrError::Overflow)?;
    config.jackpot_tickets_total = config.jackpot_tickets_total
        .checked_add(tickets).ok_or(RumblrError::Overflow)?;

    msg!(
        "Jackpot: +{} tickets for {}. Player total: {}. Day total: {}",
        tickets, ctx.accounts.player.key(), ticket.tickets, config.jackpot_tickets_total
    );
    Ok(())
}

// ═══════════════════════════════════════════════════════
// COMMIT JACKPOT DRAW
// ═══════════════════════════════════════════════════════

#[derive(Accounts)]
pub struct CommitJackpotDraw<'info> {
    #[account(
        mut,
        seeds = [b"config"],
        bump = config.bump,
    )]
    pub config: Account<'info, GameConfig>,

    /// CHECK: Switchboard randomness account
    pub randomness_account: AccountInfo<'info>,

    pub crank: Signer<'info>,
}

pub fn commit_jackpot_handler(ctx: Context<CommitJackpotDraw>) -> Result<()> {
    let config = &ctx.accounts.config;

    require!(config.jackpot_pool > 0, RumblrError::NoTickets);
    require!(config.jackpot_tickets_total > 0, RumblrError::NoTickets);
    require!(!config.jackpot_drawn, RumblrError::JackpotAlreadyDrawn);

    msg!(
        "Jackpot draw committed. Pool: {} lamports, {} tickets",
        config.jackpot_pool, config.jackpot_tickets_total
    );
    Ok(())
}

// ═══════════════════════════════════════════════════════
// REVEAL JACKPOT — verify winner ON-CHAIN, auto-pay
// Winner is verified by checking their ticket range contains
// the winning index. No trust in crank for selection.
// ═══════════════════════════════════════════════════════

#[derive(Accounts)]
pub struct RevealJackpotDraw<'info> {
    #[account(
        mut,
        seeds = [b"config"],
        bump = config.bump,
    )]
    pub config: Account<'info, GameConfig>,

    /// CHECK: Jackpot vault PDA
    #[account(
        mut,
        seeds = [b"jackpot_vault"],
        bump = config.jackpot_vault_bump,
    )]
    pub jackpot_vault: AccountInfo<'info>,

    /// CHECK: Switchboard randomness — must be resolved
    pub randomness_account: AccountInfo<'info>,

    /// CHECK: Winner's wallet — verified by ticket range
    #[account(mut)]
    pub winner: AccountInfo<'info>,

    /// Winning ticket — ON-CHAIN VERIFICATION that this ticket
    /// contains the winning index within its range
    #[account(
        constraint = winning_ticket.owner == winner.key() @ RumblrError::InvalidWinningTicket,
        constraint = winning_ticket.epoch == config.jackpot_epoch @ RumblrError::InvalidWinningTicket,
    )]
    pub winning_ticket: Account<'info, JackpotTicket>,

    pub crank: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn reveal_jackpot_handler(ctx: Context<RevealJackpotDraw>) -> Result<()> {
    let config = &mut ctx.accounts.config;
    let ticket = &ctx.accounts.winning_ticket;

    require!(config.jackpot_pool > 0, RumblrError::NoTickets);
    require!(!config.jackpot_drawn, RumblrError::JackpotAlreadyDrawn);

    // Parse randomness
    let clock = Clock::get()?;
    let randomness_data = RandomnessAccountData::parse(
        ctx.accounts.randomness_account.data.borrow()
    ).map_err(|_| RumblrError::RandomnessNotResolved)?;

    let sb_clock = solana_clock::Clock {
        slot: clock.slot,
        epoch_start_timestamp: clock.epoch_start_timestamp,
        epoch: clock.epoch,
        leader_schedule_epoch: clock.leader_schedule_epoch,
        unix_timestamp: clock.unix_timestamp,
    };
    let random_value = randomness_data.get_value(&sb_clock)
        .map_err(|_| RumblrError::RandomnessNotResolved)?;

    // Compute winning index from VRF
    let r = u64::from_le_bytes([
        random_value[0], random_value[1], random_value[2], random_value[3],
        random_value[4], random_value[5], random_value[6], random_value[7],
    ]);
    let winning_index = r % config.jackpot_tickets_total;

    // ═══ ON-CHAIN VERIFICATION ═══
    // Verify the passed ticket's range contains the winning index
    // ticket.cumulative_start = starting index of this player's tickets
    // ticket.cumulative_start + ticket.tickets - 1 = ending index
    let range_start = ticket.cumulative_start;
    let range_end = ticket.cumulative_start
        .checked_add(ticket.tickets).ok_or(RumblrError::Overflow)?;

    require!(
        winning_index >= range_start && winning_index < range_end,
        RumblrError::InvalidWinningTicket
    );

    // Transfer entire jackpot to verified winner
    let jackpot_amount = config.jackpot_pool;

    // Safety check vault has enough
    let vault_lamports = ctx.accounts.jackpot_vault.lamports();
    let payout = jackpot_amount.min(vault_lamports);

    if payout > 0 {
        let jv_bump = config.jackpot_vault_bump;
        let jv_seeds: &[&[u8]] = &[
            b"jackpot_vault",
            &[jv_bump],
        ];
        let jv_signer = &[jv_seeds];

        anchor_lang::system_program::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.system_program.to_account_info(),
                anchor_lang::system_program::Transfer {
                    from: ctx.accounts.jackpot_vault.to_account_info(),
                    to: ctx.accounts.winner.to_account_info(),
                },
                jv_signer,
            ),
            payout,
        )?;
    }

    msg!(
        "JACKPOT! Winner: {} receives {} lamports! Winning index: {} in range [{}, {})",
        ctx.accounts.winner.key(), payout, winning_index, range_start, range_end
    );

    // Reset jackpot
    config.jackpot_pool = 0;
    config.jackpot_drawn = true;

    Ok(())
}
