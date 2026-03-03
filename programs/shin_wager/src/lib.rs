use anchor_lang::prelude::*;

declare_id!("2exTZQktysE3gATBrRkmymsz35E5reE5ZGmtoedPhyFp");

#[program]
pub mod shin_wager {
    use super::*;

    pub fn initialize_config(ctx: Context<InitializeConfig>, wager_fee_bps: u16, bet_fee_bps: u16) -> Result<()> {
        let config = &mut ctx.accounts.config;
        config.admin = ctx.accounts.admin.key();
        config.wager_fee_bps = wager_fee_bps;
        config.bet_fee_bps = bet_fee_bps;
        config.collected_fees = 0;
        msg!("Config initialized!");
        Ok(())
    }

    pub fn initialize_match(ctx: Context<InitializeMatch>, match_id: u64, wager_amount: u64) -> Result<()> {
        
        // Transfer wager from Player 1 to the Match PDA Escrow (Native SOL)
        let cpi_context = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            anchor_lang::system_program::Transfer {
                from: ctx.accounts.player_1.to_account_info(),
                to: ctx.accounts.match_state.to_account_info(),
            },
        );
        anchor_lang::system_program::transfer(cpi_context, wager_amount)?;

        let match_state = &mut ctx.accounts.match_state;
        match_state.match_id = match_id;
        match_state.player_1 = ctx.accounts.player_1.key();
        match_state.player_2 = None;
        match_state.wager_amount = wager_amount;
        match_state.total_bets_p1 = 0;
        match_state.total_bets_p2 = 0;
        match_state.state = MatchState::Waiting;
        match_state.winner = None;
        
        msg!("Match {} initialized by Player 1!", match_id);
        Ok(())
    }

    pub fn join_match(ctx: Context<JoinMatch>, match_id: u64) -> Result<()> {
        let match_state = &mut ctx.accounts.match_state;
        
        require!(match_state.state == MatchState::Waiting, ErrorCode::MatchAlreadyStarted);
        require!(match_state.player_2.is_none(), ErrorCode::MatchFull);
        
        // Transfer matching wager from Player 2 to the Match PDA Escrow
        let cpi_context = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            anchor_lang::system_program::Transfer {
                from: ctx.accounts.player_2.to_account_info(),
                to: match_state.to_account_info(),
            },
        );
        anchor_lang::system_program::transfer(cpi_context, match_state.wager_amount)?;

        match_state.player_2 = Some(ctx.accounts.player_2.key());
        match_state.start_time = Clock::get()?.unix_timestamp;
        match_state.state = MatchState::InProgress;
        
        msg!("Player 2 joined! Match {} is now In Progress. Total Pool: {}", match_id, match_state.wager_amount * 2);
        Ok(())
    }

    pub fn place_bet(ctx: Context<PlaceBet>, match_id: u64, predicted_winner: Pubkey, amount: u64) -> Result<()> {
        let match_state = &mut ctx.accounts.match_state;
        
        require!(match_state.state != MatchState::Resolved, ErrorCode::MatchAlreadyResolved);
        require!(
            predicted_winner == match_state.player_1 || 
            (match_state.player_2.is_some() && predicted_winner == match_state.player_2.unwrap()),
            ErrorCode::InvalidPredictedWinner
        );

        // Transfer bet from Spectator to the Match PDA Escrow
        let cpi_context = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            anchor_lang::system_program::Transfer {
                from: ctx.accounts.spectator.to_account_info(),
                to: match_state.to_account_info(),
            },
        );
        anchor_lang::system_program::transfer(cpi_context, amount)?;

        let bet = &mut ctx.accounts.bet;
        bet.match_id = match_id;
        bet.spectator = ctx.accounts.spectator.key();
        bet.predicted_winner = predicted_winner;
        bet.amount = amount;
        bet.time_placed = Clock::get()?.unix_timestamp;

        // Update the global running totals for the pari-mutuel odds
        if predicted_winner == match_state.player_1 {
            match_state.total_bets_p1 += amount;
        } else {
            match_state.total_bets_p2 += amount;
        }

        msg!("Spectator bet {} lamports on {} recorded at time {}.", amount, predicted_winner, bet.time_placed);
        Ok(())
    }

    pub fn resolve_match(ctx: Context<ResolveMatch>, match_id: u64, winner: Pubkey) -> Result<()> {
        let match_state = &mut ctx.accounts.match_state;
        let config = &mut ctx.accounts.config;

        require!(match_state.state != MatchState::Resolved, ErrorCode::MatchAlreadyResolved);
        require!(match_state.state == MatchState::InProgress, ErrorCode::MatchNotInProgress);
        require!(
            winner == match_state.player_1 || 
            (match_state.player_2.is_some() && winner == match_state.player_2.unwrap()),
            ErrorCode::InvalidWinner
        );
        require!(ctx.accounts.winner_account.key() == winner, ErrorCode::WinnerAccountMismatch);

        // 1. Calculate and extract the 2% Wager Fee
        let total_wager_pool = match_state.wager_amount * 2;
        let wager_fee = (total_wager_pool as u128)
            .checked_mul(config.wager_fee_bps as u128)
            .unwrap()
            .checked_div(10000)
            .unwrap() as u64;

        let winner_payout = total_wager_pool.checked_sub(wager_fee).unwrap();

        // 2. Transfer the fee to the Config total and physically move lamports
        config.collected_fees += wager_fee;
        **match_state.to_account_info().try_borrow_mut_lamports()? -= wager_fee;
        **ctx.accounts.config.to_account_info().try_borrow_mut_lamports()? += wager_fee;

        // 3. Transfer the payload to the Winner
        **match_state.to_account_info().try_borrow_mut_lamports()? -= winner_payout;
        **ctx.accounts.winner_account.try_borrow_mut_lamports()? += winner_payout;

        // 4. Update the state
        match_state.state = MatchState::Resolved;
        match_state.winner = Some(winner);

        // Note: Spectators claiming their winning bets will be handled in a separate instruction (e.g. `claim_bet`)
        // to avoid exceeding compute limits by iterating over all bets here. The fee for the betting pool
        // is extracted when spectators claim.

        msg!("Match {} resolved. Winner {}. Paid {} after {} fee.", match_id, winner, winner_payout, wager_fee);
        Ok(())
    }

    pub fn claim_fees(ctx: Context<ClaimFees>) -> Result<()> {
        let config = &mut ctx.accounts.config;
        let amount = config.collected_fees;
        
        require!(amount > 0, ErrorCode::NoFeesToClaim);

        // Transfer from the Config PDA to the Admin
        **config.to_account_info().try_borrow_mut_lamports()? -= amount;
        **ctx.accounts.admin.try_borrow_mut_lamports()? += amount;

        config.collected_fees = 0;
        
        msg!("Admin claimed {} in collected fees.", amount);
        Ok(())
    }
}

// ========================
// STATE ACCOUNTS
// ========================

#[account]
pub struct Config {
    pub admin: Pubkey,
    pub wager_fee_bps: u16,
    pub bet_fee_bps: u16,
    pub collected_fees: u64,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq, Eq)]
pub enum MatchState {
    Waiting,
    InProgress,
    Resolved,
}

#[account]
pub struct Match {
    pub match_id: u64,
    pub player_1: Pubkey,
    pub player_2: Option<Pubkey>,
    pub wager_amount: u64,
    pub total_bets_p1: u64,
    pub total_bets_p2: u64,
    pub start_time: i64,
    pub state: MatchState,
    pub winner: Option<Pubkey>,
}

#[account]
pub struct Bet {
    pub match_id: u64,
    pub spectator: Pubkey,
    pub predicted_winner: Pubkey,
    pub amount: u64,
    pub time_placed: i64,
}

// ========================
// CONTEXTS
// ========================

#[derive(Accounts)]
pub struct InitializeConfig<'info> {
    #[account(
        init,
        payer = admin,
        space = 8 + 32 + 2 + 2 + 8,
        seeds = [b"config"],
        bump
    )]
    pub config: Account<'info, Config>,
    #[account(mut)]
    pub admin: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(match_id: u64)]
pub struct InitializeMatch<'info> {
    #[account(
        init,
        payer = player_1,
        space = 8 + 8 + 32 + 33 + 8 + 8 + 8 + 8 + 1 + 33, // Match size
        seeds = [b"match", match_id.to_le_bytes().as_ref()],
        bump
    )]
    pub match_state: Account<'info, Match>,
    
    #[account(
        mut,
        seeds = [b"config"],
        bump
    )]
    pub config: Account<'info, Config>,
    
    #[account(mut)]
    pub player_1: Signer<'info>,
    
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(match_id: u64)]
pub struct JoinMatch<'info> {
    #[account(
        mut,
        seeds = [b"match", match_id.to_le_bytes().as_ref()],
        bump
    )]
    pub match_state: Account<'info, Match>,
    
    #[account(mut)]
    pub player_2: Signer<'info>,
    
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(match_id: u64)]
pub struct PlaceBet<'info> {
    #[account(
        init,
        payer = spectator,
        space = 8 + 8 + 32 + 32 + 8 + 8, // Bet size
        seeds = [b"bet", match_id.to_le_bytes().as_ref(), spectator.key().as_ref()],
        bump
    )]
    pub bet: Account<'info, Bet>,
    
    #[account(
        mut,
        seeds = [b"match", match_id.to_le_bytes().as_ref()],
        bump
    )]
    pub match_state: Account<'info, Match>,
    
    #[account(mut)]
    pub spectator: Signer<'info>,
    
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(match_id: u64)]
pub struct ResolveMatch<'info> {
    #[account(
        mut,
        seeds = [b"match", match_id.to_le_bytes().as_ref()],
        bump
    )]
    pub match_state: Account<'info, Match>,
    
    #[account(
        mut,
        seeds = [b"config"],
        bump
    )]
    pub config: Account<'info, Config>,
    
    #[account(mut)]
    pub oracle: Signer<'info>,
    
    /// CHECK: We need to pass the winner's account to transfer the lamports
    #[account(mut)]
    pub winner_account: AccountInfo<'info>,
}

#[derive(Accounts)]
pub struct ClaimFees<'info> {
    #[account(
        mut,
        seeds = [b"config"],
        bump,
        has_one = admin
    )]
    pub config: Account<'info, Config>,
    
    #[account(mut)]
    pub admin: Signer<'info>,
}

#[error_code]
pub enum ErrorCode {
    #[msg("Match has already started.")]
    MatchAlreadyStarted,
    #[msg("Match is full.")]
    MatchFull,
    #[msg("Match is not in progress.")]
    MatchNotInProgress,
    #[msg("Match is already resolved.")]
    MatchAlreadyResolved,
    #[msg("Predicted winner is not a player in this match.")]
    InvalidPredictedWinner,
    #[msg("Provided winner is not a player in this match.")]
    InvalidWinner,
    #[msg("Winner account provided does not match the chosen winner.")]
    WinnerAccountMismatch,
    #[msg("No fees to claim.")]
    NoFeesToClaim,
}

