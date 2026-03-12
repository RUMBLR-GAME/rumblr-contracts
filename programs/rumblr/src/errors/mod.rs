use anchor_lang::prelude::*;

#[error_code]
pub enum RumblrError {
    // Auth
    #[msg("Unauthorized caller")]
    Unauthorized,
    #[msg("Protocol is paused")]
    Paused,

    // Lobby
    #[msg("Invalid tier index")]
    InvalidTier,
    #[msg("Lobby full (max 100)")]
    LobbyFull,
    #[msg("Lobby not open")]
    LobbyNotOpen,
    #[msg("Already joined")]
    AlreadyJoined,
    #[msg("Not enough players (min 5)")]
    NotEnoughPlayers,

    // Game
    #[msg("Game not active")]
    GameNotActive,
    #[msg("Game not finished")]
    GameNotFinished,
    #[msg("Player not alive")]
    PlayerNotAlive,
    #[msg("Cannot jeet before round 2")]
    JeetTooEarly,
    #[msg("Game already settled")]
    AlreadySettled,
    #[msg("Not the winner")]
    NotWinner,
    #[msg("Insufficient pot for payout")]
    InsufficientPot,

    // Timeouts
    #[msg("Game not timed out yet")]
    NotTimedOut,
    #[msg("Lobby timed out")]
    LobbyTimedOut,

    // Randomness
    #[msg("Randomness not resolved")]
    RandomnessNotResolved,
    #[msg("Randomness expired")]
    RandomnessExpired,
    #[msg("Wrong randomness account")]
    WrongRandomness,

    // Jackpot
    #[msg("Jackpot not due")]
    JackpotNotDue,
    #[msg("No tickets")]
    NoTickets,
    #[msg("Jackpot already drawn today")]
    JackpotAlreadyDrawn,
    #[msg("Invalid winning ticket")]
    InvalidWinningTicket,

    // Referral
    #[msg("Nothing to claim")]
    NothingToClaim,
    #[msg("Referral already processed for this game")]
    AlreadyProcessed,

    // Math
    #[msg("Math overflow")]
    Overflow,
    #[msg("Division by zero")]
    DivByZero,
}
