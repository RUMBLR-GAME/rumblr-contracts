# RUMBLR.XYZ — Solana Smart Contracts

**PvP Battle Royale on Solana** — Last degen standing wins 88%.

Program ID: `Awn4wkZLv6dbru2waxBKqB8U4snSwM6nXgNwGEvUHyKP`

## How It Works

Fixed buy-in sit-and-go battle royale. Players join a lobby, game starts when minimum players reached. Every 4 seconds, one player is randomly eliminated via Switchboard VRF. Last player standing wins 88% of the pot. 10% goes to a daily jackpot. 2% platform fee.

## Architecture

- **16 instructions** across 12 files (~1,870 lines Rust)
- **Non-custodial** — all SOL held in PDA vaults, admin cannot touch funds
- **Provably fair** — elimination randomness via Switchboard VRF (on-chain verifiable)
- **Instant payouts** — winner receives SOL automatically on game settlement

## Revenue Split (deducted upfront at game start)

| Share | Destination |
|-------|-------------|
| 88% | Game pot (winner takes all) |
| 10% | Daily jackpot vault |
| 2% | Platform (1% to referrer if referred) |

## Instructions

| Instruction | Caller | Description |
|-------------|--------|-------------|
| `initialize` | Admin | Set up global config, jackpot vault, referral pool |
| `create_lobby` | Crank | Create a new game lobby for a specific tier |
| `join_lobby` | Player | Join a lobby by paying the buy-in |
| `start_game` | Crank | Start game when min players reached, split funds |
| `commit_round` | Crank | Commit Switchboard VRF randomness |
| `reveal_round` | Crank | Reveal randomness, eliminate a player |
| `cash_out` | Player | Jeet mid-game with multiplier (0.75x–2.50x) |
| `settle_game` | Crank | Pay winner automatically |
| `claim_refund` | Player | Reclaim buy-in if lobby times out (10 min) or game stalls (1 hr) |
| `set_pause` | Admin | Emergency pause (players can always exit even when paused) |
| `register_referral` | Player | Register a referral code |
| `process_referral` | Crank | Move referral earnings to referrer vault |
| `claim_referral_earnings` | Referrer | Withdraw referral earnings |
| `add_jackpot_tickets` | Crank | Award jackpot tickets to game participants |
| `commit_jackpot_draw` | Crank | Commit VRF for daily jackpot draw |
| `reveal_jackpot_draw` | Crank | Reveal jackpot winner, pay out |

## Tiers

| Buy-in | Min Players |
|--------|-------------|
| 0.05 SOL | 5 |
| 0.10 SOL | 5 |
| 0.50 SOL | 5 |
| 1.00 SOL | 5 |
| 5.00 SOL | 5 |

## Security

- All transfers via `invoke_signed` CPI — no direct lamport manipulation
- Players can always exit (cash_out, refund, settle work when paused)
- Double-processing prevention via `last_processed_game` guard
- 10-minute lobby timeout, 1-hour game stall timeout
- Referral system fully automated via PDA-controlled ref_pool

## Build

Requires Rust 1.85.0 and Anchor 0.30.1.

```bash
cargo build-sbf
```

## License

All rights reserved. Source published for transparency and security review.

## Links

- Website: [rumblr.xyz](https://rumblr.xyz)
- X: [@rumblrxyz](https://x.com/rumblrxyz)
