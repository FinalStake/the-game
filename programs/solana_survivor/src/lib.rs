// lib.rs - Complete Solana Survivor Contract with Phase 3 + Fixed Refund Logic

use anchor_lang::prelude::*;
use anchor_lang::solana_program::system_instruction;

declare_id!("2VZKC2kK7AJk1iTc748x1e9zTMp4Uje4dYMhwGBL1mZY");

#[program]
pub mod solana_survivor {
    use super::*;

    pub fn initialize(ctx: Context<Initialize>, admin: Pubkey) -> Result<()> {
        let game_registry = &mut ctx.accounts.game_registry;
        game_registry.game_count = 0;
        game_registry.total_games_created = 0;
        game_registry.admin = admin; // ✅ Set admin at deployment
        msg!("Game Registry initialized with admin: {}", admin);
        Ok(())
    }

    pub fn create_game(
        ctx: Context<CreateGame>,
        name: String,
        entry_fee: u64,
        max_players: u8,
        start_time: i64,
        game_duration_hours: u8,
    ) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let game_registry = &mut ctx.accounts.game_registry;
        let clock = Clock::get()?;

        require!(max_players >= 2, ErrorCode::InvalidMaxPlayers);
        require!(max_players <= 100, ErrorCode::InvalidMaxPlayers);
        require!(entry_fee > 0, ErrorCode::InvalidEntryFee);
        require!(start_time > clock.unix_timestamp, ErrorCode::InvalidStartTime);
        //require!(game_duration_hours >= 1 && game_duration_hours <= 24, ErrorCode::InvalidGameDuration);

        game.game_id = game_registry.game_count;
        game.name = name;
        game.creator = ctx.accounts.creator.key();
        game.entry_fee = entry_fee;
        game.max_players = max_players;
        game.current_players = 0;
        game.start_time = start_time;
        game.expire_time = start_time + 1800; // ✅ 30 minute deadline
        game.status = GameStatus::WaitingForPlayers;
        game.prize_pool = 0;
        game.players = Vec::new();
        game.game_started = false;
        game.refunded_players = Vec::new();
        game.current_phase = 0;
        game.phase_start_time = 0;
        game.phase_end_time = 0;
        game.phase_advance_deadline = 0;
        game.phase3_prize_claimed = false;

        let total_duration = (game_duration_hours as u64) * 3600;
        game.phases = PhaseDurations {
            phase1_duration: total_duration / 3,
            phase2_duration: total_duration / 3,
            phase3_duration: total_duration / 3,
        };

        let (required_games, max_per_opponent) = game.calculate_phase2_requirements();
        game.phase2_required_games = required_games;
        game.phase2_max_games_per_opponent = max_per_opponent;

        game.phase3_ready_deadline = 0;
        game.phase3_extended_deadline = 0;
        game.phase3_players_ready = 0;
        game.phase3_started = false;
        game.phase3_winner = None;
        game.platform_fee_collected = 0;

        game_registry.game_count += 1;
        game_registry.total_games_created += 1;

        emit!(GameCreated {
            game_id: game.game_id,
            creator: game.creator,
            entry_fee: game.entry_fee,
            max_players: game.max_players,
            start_time: game.start_time,
            phase2_required_games: required_games,
            phase2_max_games_per_opponent: max_per_opponent,
        });

        Ok(())
    }

    pub fn enter_game(ctx: Context<EnterGame>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let player = &ctx.accounts.player;
        let clock = Clock::get()?;

        require!(game.status == GameStatus::WaitingForPlayers, ErrorCode::GameNotOpen);
        require!(!game.game_started, ErrorCode::GameAlreadyStarted);
        require!(game.current_players < game.max_players, ErrorCode::GameFull);
        require!(!game.players.contains(&player.key()), ErrorCode::AlreadyJoined);
        require!(clock.unix_timestamp < game.start_time, ErrorCode::GameExpired);

        let transfer_ix = system_instruction::transfer(&player.key(), &game.key(), game.entry_fee);
        anchor_lang::solana_program::program::invoke(
            &transfer_ix,
            &[player.to_account_info(), game.to_account_info(), ctx.accounts.system_program.to_account_info()],
        )?;

        game.players.push(player.key());
        game.current_players += 1;
        game.prize_pool += game.entry_fee;

        if game.current_players == game.max_players {
            game.status = GameStatus::ReadyToStart;
        }

        emit!(PlayerJoined {
            game_id: game.game_id,
            player: player.key(),
            current_players: game.current_players,
        });

        Ok(())
    }

    // ✅ MODIFICAT - Minim 3 jucători + deadline 30 minute
    pub fn start_game(ctx: Context<StartGame>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let clock = Clock::get()?;

        require!(game.creator == ctx.accounts.creator.key(), ErrorCode::NotCreator);
        require!(!game.game_started, ErrorCode::GameAlreadyStarted);
        require!(game.current_players >= 3, ErrorCode::NotEnoughPlayers); // ✅ Minim 3 jucători
        require!(clock.unix_timestamp >= game.start_time, ErrorCode::GameNotStarted);
        
        // ✅ Verifică că nu au trecut mai mult de 30 minute de la start_time
        let start_deadline = game.start_time + 1800; // 30 minute
        require!(clock.unix_timestamp <= start_deadline, ErrorCode::StartWindowExpired);

        game.game_started = true;
        game.status = GameStatus::InProgress;
        game.current_phase = 1;
        game.phase_start_time = clock.unix_timestamp;
        game.phase_end_time = clock.unix_timestamp + game.phases.phase1_duration as i64;
        game.phase_advance_deadline = game.phase_end_time + 600;

        emit!(GameStarted {
            game_id: game.game_id,
            start_time: clock.unix_timestamp,
            phase1_end_time: game.phase_end_time,
        });

        Ok(())
    }

    // ✅ MODIFICAT - Creator poate anula DOAR în primele 30 minute
    pub fn creator_cancel_game(ctx: Context<CreatorCancelGame>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let clock = Clock::get()?;

        require!(game.creator == ctx.accounts.creator.key(), ErrorCode::NotCreator);
        require!(!game.game_started, ErrorCode::GameAlreadyStarted);
        
        // ✅ Creator poate anula DOAR în primele 30 minute de la start_time
        let cancel_deadline = game.start_time + 1800; // 30 minute
        require!(clock.unix_timestamp <= cancel_deadline, ErrorCode::CancelWindowExpired);
        
        game.status = GameStatus::Cancelled;
        
        emit!(GameCancelled {
            game_id: game.game_id,
            cancelled_at: clock.unix_timestamp,
        });

        Ok(())
    }

    // ✅ MODIFICAT - Creator NU poate lua refund dacă a pierdut deadline-ul
    pub fn claim_refund(ctx: Context<ClaimRefund>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let player = &ctx.accounts.player;
        let clock = Clock::get()?;

        require!(
            game.status == GameStatus::Cancelled || 
            game.status == GameStatus::Expired ||
            game.status == GameStatus::ExpiredWithPenalty,
            ErrorCode::GameNotCancelled
        );
        require!(game.players.contains(&player.key()), ErrorCode::NotInGame);
        require!(!game.refunded_players.contains(&player.key()), ErrorCode::AlreadyRefunded);
        
        // ✅ Verifică dacă creator-ul poate lua refund
        if player.key() == game.creator {
            let deadline = game.start_time + 1800; // 30 minute
            
            // Dacă au trecut 30 minute și statusul e ExpiredWithPenalty, creator-ul și-a pierdut banii
            if clock.unix_timestamp > deadline && game.status == GameStatus::ExpiredWithPenalty {
                return Err(ErrorCode::CreatorForfeitedFunds.into());
            }
        }

        **game.to_account_info().try_borrow_mut_lamports()? -= game.entry_fee;
        **player.to_account_info().try_borrow_mut_lamports()? += game.entry_fee;
        game.refunded_players.push(player.key());

        emit!(RefundClaimed {
            game_id: game.game_id,
            player: player.key(),
            amount: game.entry_fee,
        });

        Ok(())
    }

    // ✅ NOUĂ FUNCȚIE - Players pot forța refund după 30 minute
    pub fn force_refund_expired_game(ctx: Context<ForceRefund>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let player = &ctx.accounts.player;
        let clock = Clock::get()?;

        require!(game.players.contains(&player.key()), ErrorCode::NotInGame);
        require!(!game.refunded_players.contains(&player.key()), ErrorCode::AlreadyRefunded);
        require!(!game.game_started, ErrorCode::GameAlreadyStarted);
        require!(game.status == GameStatus::WaitingForPlayers, ErrorCode::GameNotOpen);
        
        // ✅ Verifică că au trecut 30 minute de la start_time
        let refund_available_time = game.start_time + 1800; // 30 minute
        require!(clock.unix_timestamp >= refund_available_time, ErrorCode::RefundNotYetAvailable);
        
        // ✅ Orice player poate forța refund dacă:
        // - Sunt < 3 jucători ȘI creator-ul nu a anulat
        // - Sunt ≥ 3 jucători ȘI creator-ul nu a pornit jocul
        let should_have_started = game.current_players >= 3;
        let should_have_cancelled = game.current_players < 3;
        
        require!(
            should_have_started || should_have_cancelled,
            ErrorCode::InvalidRefundCondition
        );

        // Transfer refund
        **game.to_account_info().try_borrow_mut_lamports()? -= game.entry_fee;
        **player.to_account_info().try_borrow_mut_lamports()? += game.entry_fee;
        game.refunded_players.push(player.key());
        
        // ✅ Marchează jocul ca ExpiredWithPenalty (creator pierde funds)
        if game.status != GameStatus::ExpiredWithPenalty {
            game.status = GameStatus::ExpiredWithPenalty;
            
            emit!(GameExpiredWithPenalty {
                game_id: game.game_id,
                expired_at: clock.unix_timestamp,
                reason: if should_have_started {
                    "Creator failed to start game with sufficient players"
                } else {
                    "Creator failed to cancel game with insufficient players"
                }.to_string(),
            });
        }

        emit!(ForcedRefundClaimed {
            game_id: game.game_id,
            player: player.key(),
            amount: game.entry_fee,
        });

        Ok(())
    }

    pub fn initialize_player_state(ctx: Context<InitializePlayerState>) -> Result<()> {
        let player_state = &mut ctx.accounts.player_state;
        let game = &ctx.accounts.game;

        require!(game.game_started, ErrorCode::GameNotStarted);
        require!(game.players.contains(&ctx.accounts.player.key()), ErrorCode::NotInGame);

        player_state.player = ctx.accounts.player.key();
        player_state.game_id = game.game_id;
        player_state.virtual_balance = game.entry_fee * 10;
        player_state.total_earned = 0;
        player_state.last_claim_time = Clock::get()?.unix_timestamp;
        player_state.has_active_allocation = false;
        player_state.allocations = ResourceAllocations::default();
        player_state.phase2_games_played = 0;
        player_state.phase2_games_won = 0;
        player_state.phase2_opponents_played = Vec::new();
        player_state.phase2_requirement_met = false;
        player_state.phase2_penalty_applied = false;
        player_state.phase3_prize_claimed = false;

        Ok(())
    }

    pub fn initialize_pool_state(ctx: Context<InitializePoolState>) -> Result<()> {
        let pool_state = &mut ctx.accounts.pool_state;
        let game = &ctx.accounts.game;
        let clock = Clock::get()?;

        require!(game.game_started, ErrorCode::GameNotStarted);

        pool_state.game_id = game.game_id;
        pool_state.mining_pool_total = 0;
        pool_state.farming_pool_total = 0;
        pool_state.trading_pool_total = 0;
        pool_state.research_pool_total = 0;
        pool_state.social_pool_total = 0;
        pool_state.social_pool_participants = 0;
        pool_state.farming_season = 0;
        pool_state.trading_market_state = 1;
        pool_state.last_event_time = clock.unix_timestamp;

        Ok(())
    }

    pub fn submit_allocations(
        ctx: Context<SubmitAllocations>,
        mining: u64,
        farming: u64,
        trading: u64,
        research: u64,
        social: u64,
    ) -> Result<()> {
        let player_state = &mut ctx.accounts.player_state;
        let pool_state = &mut ctx.accounts.pool_state;
        let game = &ctx.accounts.game;

        require!(game.current_phase == 1, ErrorCode::InvalidPhase);

        let total = mining + farming + trading + research + social;
        require!(total == player_state.virtual_balance, ErrorCode::InvalidAllocation);

        if player_state.has_active_allocation {
            pool_state.mining_pool_total -= player_state.allocations.mining;
            pool_state.farming_pool_total -= player_state.allocations.farming;
            pool_state.trading_pool_total -= player_state.allocations.trading;
            pool_state.research_pool_total -= player_state.allocations.research;
            pool_state.social_pool_total -= player_state.allocations.social;
            if player_state.allocations.social > 0 {
                pool_state.social_pool_participants = pool_state.social_pool_participants.saturating_sub(1);
            }
        }

        player_state.allocations = ResourceAllocations { mining, farming, trading, research, social };
        player_state.has_active_allocation = true;

        pool_state.mining_pool_total += mining;
        pool_state.farming_pool_total += farming;
        pool_state.trading_pool_total += trading;
        pool_state.research_pool_total += research;
        pool_state.social_pool_total += social;
        if social > 0 {
            pool_state.social_pool_participants += 1;
        }

        Ok(())
    }

    pub fn claim_rewards(ctx: Context<ClaimRewards>) -> Result<()> {
        let player_state = &mut ctx.accounts.player_state;
        let pool_state = &ctx.accounts.pool_state;
        let game = &ctx.accounts.game;
        let clock = Clock::get()?;

        require!(game.current_phase == 1, ErrorCode::InvalidPhase);
        if !player_state.has_active_allocation { return Ok(()); }

        let current_time = clock.unix_timestamp;
        let phase_end = game.phase_end_time;
        let effective_time = if current_time > phase_end { phase_end } else { current_time };
        let time_elapsed = effective_time - player_state.last_claim_time;
        if time_elapsed <= 0 { return Ok(()); }

        let hours_elapsed = time_elapsed as f64 / 3600.0;
        let mut total_rewards: u64 = 0;

        if player_state.allocations.mining > 0 {
            let base_rate = 7.0;
            let difficulty_factor = 1.0 - (pool_state.mining_pool_total as f64 / 10_000_000_000_000.0).min(0.5);
            let mining_rate = base_rate * difficulty_factor;
            total_rewards += (player_state.allocations.mining as f64 * mining_rate * hours_elapsed) as u64;
        }

        if player_state.allocations.farming > 0 {
            let season_multiplier = match pool_state.farming_season % 4 { 0 => 30.0, 1 => 20.0, 2 => 10.0, _ => 24.0 };
            let farming_rate = 10.0 * season_multiplier;
            total_rewards += (player_state.allocations.farming as f64 * farming_rate * hours_elapsed) as u64;
        }

        if player_state.allocations.trading > 0 {
            let market_multiplier = match pool_state.trading_market_state { 0 => -60.0, 1 => 20.0, 2 => 100.0, _ => 0.0 };
            let result = player_state.allocations.trading as f64 * market_multiplier * hours_elapsed;
            if result > 0.0 { total_rewards += result as u64; }
        }

        if player_state.allocations.social > 0 {
            let base_rate = 4.0;
            let collaboration_multiplier = 1.0 + (pool_state.social_pool_participants as f64 * 0.1).min(2.0);
            let social_rate = base_rate * collaboration_multiplier;
            total_rewards += (player_state.allocations.social as f64 * social_rate * hours_elapsed) as u64;
        }

        player_state.virtual_balance += total_rewards;
        player_state.total_earned += total_rewards;
        player_state.last_claim_time = effective_time;

        Ok(())
    }

    pub fn claim_phase_end_rewards(ctx: Context<ClaimPhaseEndRewards>) -> Result<()> {
        let player_state = &mut ctx.accounts.player_state;
        let pool_state = &ctx.accounts.pool_state;
        let game = &ctx.accounts.game;

        require!(game.current_phase > 1, ErrorCode::PhaseNotEnded);
        let phase_just_ended = game.current_phase - 1;

        if phase_just_ended == 2 && !player_state.phase2_penalty_applied {
            let required_games = game.phase2_required_games;
            let requirement_met = player_state.check_phase2_requirement(required_games);

            if !requirement_met {
                let penalty = player_state.virtual_balance / 2;
                player_state.virtual_balance -= penalty;
                player_state.phase2_penalty_applied = true;

                emit!(Phase2PenaltyApplied {
                    player: player_state.player,
                    games_played: player_state.phase2_games_played,
                    required_games,
                    penalty_amount: penalty,
                });
            } else {
                player_state.phase2_requirement_met = true;
            }
        }

        Ok(())
    }

    pub fn advance_phase(ctx: Context<AdvancePhase>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let clock = Clock::get()?;

        require!(game.game_started, ErrorCode::GameNotStarted);
        require!(clock.unix_timestamp >= game.phase_end_time, ErrorCode::PhaseNotEnded);

        let is_creator = game.creator == ctx.accounts.caller.key();
        let timeout_passed = clock.unix_timestamp >= game.phase_advance_deadline;
        require!(is_creator || timeout_passed, ErrorCode::NotAuthorizedToAdvance);

        game.current_phase += 1;
        game.phase_start_time = clock.unix_timestamp;

        let phase_duration = match game.current_phase {
            2 => game.phases.phase2_duration as i64,
            3 => game.phases.phase3_duration as i64,
            _ => 0,
        };

        game.phase_end_time = clock.unix_timestamp + phase_duration;
        game.phase_advance_deadline = game.phase_end_time + 600;

        emit!(PhaseAdvanced {
            game_id: game.game_id,
            new_phase: game.current_phase,
            phase_end_time: game.phase_end_time,
        });

        Ok(())
    }

    pub fn create_challenge(
        ctx: Context<CreateChallenge>,
        opponent: Pubkey,
        timestamp: i64,
        bet_amount: u64,
        game_type: MiniGameType,
    ) -> Result<()> {
        let challenge = &mut ctx.accounts.challenge;
        let game = &ctx.accounts.game;
        let player_state = &ctx.accounts.player_state;

        require!(game.current_phase == 2, ErrorCode::InvalidPhase);
        require!(player_state.virtual_balance >= bet_amount, ErrorCode::InsufficientBalance);
        require!(game.players.contains(&opponent), ErrorCode::OpponentNotInGame);
        require!(opponent != ctx.accounts.challenger.key(), ErrorCode::CannotChallengeSelf);
        require!(player_state.can_challenge_opponent(&opponent, game.phase2_max_games_per_opponent), ErrorCode::MaxGamesPerOpponentReached);

        challenge.challenge_id = timestamp as u64;
        challenge.game_id = game.game_id;
        challenge.challenger = ctx.accounts.challenger.key();
        challenge.opponent = opponent;
        challenge.bet_amount = bet_amount;
        challenge.game_type = game_type;
        challenge.status = ChallengeStatus::Pending;
        challenge.created_at = timestamp;
        challenge.accepted_at = None;
        challenge.game_started_at = None;
        challenge.winner = None;
        challenge.opponent_decline_count = 0;

        emit!(ChallengeCreated {
            challenge_id: challenge.challenge_id,
            game_id: game.game_id,
            challenger: challenge.challenger,
            opponent: challenge.opponent,
            bet_amount: challenge.bet_amount,
        });

        Ok(())
    }

    pub fn respond_challenge(ctx: Context<RespondChallenge>, accept: bool) -> Result<()> {
        let challenge = &mut ctx.accounts.challenge;
        let opponent_state = &ctx.accounts.opponent_state;
        let clock = Clock::get()?;

        require!(challenge.status == ChallengeStatus::Pending, ErrorCode::InvalidChallengeStatus);
        require!(challenge.opponent == ctx.accounts.opponent.key(), ErrorCode::NotChallengeOpponent);

        if accept {
            require!(opponent_state.virtual_balance >= challenge.bet_amount, ErrorCode::InsufficientBalance);
            challenge.status = ChallengeStatus::Accepted;
            challenge.accepted_at = Some(clock.unix_timestamp);
        } else {
            challenge.opponent_decline_count += 1;
            if challenge.opponent_decline_count >= 5 {
                challenge.status = ChallengeStatus::ForcedAccept;
            }
        }

        Ok(())
    }

    pub fn ready_for_game(ctx: Context<ReadyForGame>) -> Result<()> {
        let challenge = &mut ctx.accounts.challenge;
        require!(challenge.status == ChallengeStatus::Accepted || challenge.status == ChallengeStatus::ForcedAccept, ErrorCode::InvalidChallengeStatus);
        let player = ctx.accounts.player.key();
        require!(player == challenge.challenger || player == challenge.opponent, ErrorCode::NotChallengeParticipant);
        challenge.status = ChallengeStatus::BothReady;
        Ok(())
    }

    pub fn start_mini_game(ctx: Context<StartMiniGame>) -> Result<()> {
        let challenge = &mut ctx.accounts.challenge;
        let clock = Clock::get()?;
        require!(challenge.status == ChallengeStatus::BothReady, ErrorCode::InvalidChallengeStatus);
        challenge.status = ChallengeStatus::InProgress;
        challenge.game_started_at = Some(clock.unix_timestamp);
        Ok(())
    }

    pub fn claim_mini_game_win(ctx: Context<ClaimMiniGameWin>, winner: Pubkey) -> Result<()> {
        let challenge = &mut ctx.accounts.challenge;
        let winner_state = &mut ctx.accounts.winner_state;
        let loser_state = &mut ctx.accounts.loser_state;

        require!(challenge.status == ChallengeStatus::InProgress, ErrorCode::InvalidChallengeStatus);
        require!(winner == challenge.challenger || winner == challenge.opponent, ErrorCode::InvalidWinner);

        let loser = if winner == challenge.challenger { challenge.opponent } else { challenge.challenger };
        let bet_amount = challenge.bet_amount;

        require!(loser_state.virtual_balance >= bet_amount, ErrorCode::InsufficientBalance);

        loser_state.virtual_balance -= bet_amount;
        winner_state.virtual_balance += bet_amount;
        winner_state.record_game_played(&loser, true)?;
        loser_state.record_game_played(&winner, false)?;
        challenge.status = ChallengeStatus::Completed;
        challenge.winner = Some(winner);

        emit!(MiniGameCompleted {
            challenge_id: challenge.challenge_id,
            winner,
            loser,
            bet_amount,
        });

        Ok(())
    }

    // ==================== PHASE 3 ====================

    pub fn advance_to_phase3(ctx: Context<AdvanceToPhase3>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let clock = Clock::get()?;

        require!(game.current_phase == 2, ErrorCode::InvalidPhase);
        require!(game.game_started, ErrorCode::GameNotStarted);

        let time_since_phase_start = clock.unix_timestamp - game.phase_start_time;
        if ctx.accounts.caller.key() != game.creator {
            require!(time_since_phase_start >= 300, ErrorCode::OnlyCreatorCanAdvanceEarly);
        }

        require!(clock.unix_timestamp >= game.phase_end_time, ErrorCode::PhaseNotEnded);

        game.current_phase = 3;
        game.phase_start_time = clock.unix_timestamp;
        game.phase_end_time = clock.unix_timestamp + game.phases.phase3_duration as i64;
        game.phase3_ready_deadline = clock.unix_timestamp + 1800;
        game.phase3_extended_deadline = 0;
        game.phase3_players_ready = 0;
        game.phase3_started = false;
        game.phase3_winner = None;

        emit!(PhaseAdvanced {
            game_id: game.game_id,
            new_phase: 3,
            phase_end_time: game.phase_end_time,
        });

        Ok(())
    }

    pub fn mark_ready_phase3(ctx: Context<MarkReadyPhase3>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let ready_state = &mut ctx.accounts.ready_state;
        let clock = Clock::get()?;

        require!(game.current_phase == 3, ErrorCode::InvalidPhase);
        require!(!game.phase3_started, ErrorCode::Phase3AlreadyStarted);

        let deadline = if game.phase3_extended_deadline > 0 { game.phase3_extended_deadline } else { game.phase3_ready_deadline };
        require!(clock.unix_timestamp <= deadline, ErrorCode::ReadyDeadlineExpired);
        require!(game.players.contains(&ctx.accounts.player.key()), ErrorCode::NotInGame);

        if !ready_state.ready {
            ready_state.game_id = game.game_id;
            ready_state.player = ctx.accounts.player.key();
            ready_state.ready = true;
            ready_state.marked_ready_at = clock.unix_timestamp;
            ready_state.bump = ctx.bumps.ready_state;
            game.phase3_players_ready += 1;
        }

        Ok(())
    }

    pub fn start_phase3_game<'info>(ctx: Context<'_, '_, 'info, 'info, StartPhase3Game<'info>>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let clock = Clock::get()?;
    
        require!(game.current_phase == 3, ErrorCode::InvalidPhase);
        require!(!game.phase3_started, ErrorCode::Phase3AlreadyStarted);
    
        // ✅ Count eligible players (those who met phase 2 requirements)
        let eligible_players_count = count_eligible_players_for_phase3(ctx.remaining_accounts, game)?;
        let all_eligible_ready = eligible_players_count > 0 && game.phase3_players_ready == eligible_players_count;
    
        // ✅ Allow start if: deadline passed OR all eligible players are ready
        let deadline = if game.phase3_extended_deadline > 0 { 
            game.phase3_extended_deadline 
        } else { 
            game.phase3_ready_deadline 
        };
        
        require!(
            clock.unix_timestamp >= deadline || all_eligible_ready,
            ErrorCode::ReadyPeriodNotExpired
        );
    
        let ready_count = game.phase3_players_ready;
    
        if ready_count == 0 {
            if game.phase3_extended_deadline == 0 {
                game.phase3_extended_deadline = clock.unix_timestamp + 3600;
                return Ok(());
            } else {
                game.phase3_winner = None;
                game.status = GameStatus::Completed;
                return Ok(());
            }
        }
    
        if ready_count == 1 {
            let ready_player = find_ready_player(ctx.remaining_accounts, game)?;
            game.phase3_winner = Some(ready_player);
            game.status = GameStatus::Completed;
            let platform_fee = game.prize_pool / 100;
            game.platform_fee_collected += platform_fee;
            return Ok(());
        }
    
        game.phase3_started = true;
        Ok(())
    }

    pub fn submit_phase3_winner(ctx: Context<SubmitPhase3Winner>, winner: Pubkey) -> Result<()> {
        let game = &mut ctx.accounts.game;
        
        require!(game.current_phase == 3, ErrorCode::InvalidPhase);
        require!(game.phase3_started, ErrorCode::Phase3NotStarted);
        require!(game.phase3_winner.is_none(), ErrorCode::WinnerAlreadyDeclared);
        require!(game.players.contains(&winner), ErrorCode::NotInGame);
        
        game.phase3_winner = Some(winner);
        game.status = GameStatus::Completed;
        
        let platform_fee = game.prize_pool / 100;
        game.platform_fee_collected += platform_fee;
        
        emit!(Phase3WinnerDeclared {
            game_id: game.game_id,
            winner,
            prize_amount: game.prize_pool - platform_fee,
        });
        
        Ok(())
    }
    
    pub fn claim_phase3_prize(ctx: Context<ClaimPhase3Prize>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let winner = &ctx.accounts.winner;
        
        require!(game.current_phase == 3, ErrorCode::InvalidPhase);
        require!(game.status == GameStatus::Completed, ErrorCode::GameNotCompleted);
        require!(game.phase3_winner.is_some(), ErrorCode::NoWinnerDeclared);
        require!(!game.phase3_prize_claimed, ErrorCode::AlreadyClaimed);
        
        let winner_pubkey = game.phase3_winner.unwrap();
        require!(winner_pubkey == winner.key(), ErrorCode::NotWinner);
        
        require!(
            game.prize_pool > game.platform_fee_collected, 
            ErrorCode::NoPrizeToCollect
        );
        
        let prize_amount = game.prize_pool
            .checked_sub(game.platform_fee_collected)
            .ok_or(ErrorCode::NoPrizeToCollect)?;
        
        require!(prize_amount > 0, ErrorCode::NoPrizeToCollect);
        
        **game.to_account_info().try_borrow_mut_lamports()? -= prize_amount;
        **winner.to_account_info().try_borrow_mut_lamports()? += prize_amount;
        
        game.phase3_prize_claimed = true;
        game.prize_pool = 0;
        
        emit!(Phase3PrizeClaimed {
            game_id: game.game_id,
            winner: winner.key(),
            amount: prize_amount,
        });
        
        Ok(())
    }

    pub fn claim_platform_fee(ctx: Context<ClaimPlatformFee>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        require!(ctx.accounts.admin.key() == game.creator, ErrorCode::Unauthorized);
        let fee_amount = game.platform_fee_collected;
        require!(fee_amount > 0, ErrorCode::NoFeeToCollect);

        **game.to_account_info().try_borrow_mut_lamports()? -= fee_amount;
        **ctx.accounts.admin.to_account_info().try_borrow_mut_lamports()? += fee_amount;
        game.platform_fee_collected = 0;

        Ok(())
    }

    // ==================== ADMIN FUNCTIONS ====================

    // ✅ ADMIN: Start Game (when creator doesn't respond)
    pub fn admin_start_game(ctx: Context<AdminStartGame>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let game_registry = &ctx.accounts.game_registry;
        let clock = Clock::get()?;

        // Verify admin
        require!(ctx.accounts.admin.key() == game_registry.admin, ErrorCode::NotAdmin);
        require!(!game.game_started, ErrorCode::GameAlreadyStarted);
        require!(game.current_players >= 3, ErrorCode::NotEnoughPlayers);
        require!(clock.unix_timestamp >= game.start_time, ErrorCode::GameNotStarted);

        game.game_started = true;
        game.status = GameStatus::InProgress;
        game.current_phase = 1;
        game.phase_start_time = clock.unix_timestamp;
        game.phase_end_time = clock.unix_timestamp + game.phases.phase1_duration as i64;
        game.phase_advance_deadline = game.phase_end_time + 600;

        emit!(GameStarted {
            game_id: game.game_id,
            start_time: clock.unix_timestamp,
            phase1_end_time: game.phase_end_time,
        });

        Ok(())
    }

    // ✅ ADMIN: Advance Phase (anytime)
    pub fn admin_advance_phase(ctx: Context<AdminAdvancePhase>) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let game_registry = &ctx.accounts.game_registry;
        let clock = Clock::get()?;

        // Verify admin
        require!(ctx.accounts.admin.key() == game_registry.admin, ErrorCode::NotAdmin);
        require!(game.game_started, ErrorCode::GameNotStarted);
        require!(game.current_phase < 3, ErrorCode::InvalidPhase);

        game.current_phase += 1;
        game.phase_start_time = clock.unix_timestamp;

        match game.current_phase {
            2 => {
                game.phase_end_time = clock.unix_timestamp + game.phases.phase2_duration as i64;
                game.phase_advance_deadline = game.phase_end_time + 600;
            },
            3 => {
                game.phase_end_time = clock.unix_timestamp + game.phases.phase3_duration as i64;
                game.phase3_ready_deadline = clock.unix_timestamp + 300; // 5 minutes
                game.phase3_extended_deadline = clock.unix_timestamp + 900; // 15 minutes total
            },
            _ => {}
        }

        emit!(PhaseAdvanced {
            game_id: game.game_id,
            new_phase: game.current_phase,
            phase_end_time: game.phase_end_time,
        });

        Ok(())
    }

    // ✅ ADMIN: Close Purge if No Players Ready (redistribute 25% admin, 75% to purge players)
    pub fn admin_close_purge_no_ready<'info>(
        ctx: Context<'_, '_, 'info, 'info, AdminClosePurgeNoReady<'info>>
    ) -> Result<()> {
        let game = &mut ctx.accounts.game;
        let game_registry = &ctx.accounts.game_registry;
        let clock = Clock::get()?;

        // Verify admin
        require!(ctx.accounts.admin.key() == game_registry.admin, ErrorCode::NotAdmin);
        require!(game.current_phase == 3, ErrorCode::InvalidPhase);
        require!(clock.unix_timestamp > game.phase3_extended_deadline, ErrorCode::ReadyPeriodNotExpired);
        require!(game.phase3_players_ready == 0, ErrorCode::SomePlayersReady);

        // Calculate redistribution: 25% admin, 75% to purge players
        let platform_fee = game.prize_pool
            .checked_mul(25)
            .ok_or(ErrorCode::MathOverflow)?
            .checked_div(100)
            .ok_or(ErrorCode::InvalidCalculation)?;

        let player_share_total = game.prize_pool
            .checked_sub(platform_fee)
            .ok_or(ErrorCode::MathOverflow)?;

        // Count players in purge (those who met phase 2 requirements)
        let mut purge_players = Vec::new();
        for player_pubkey in &game.players {
            for acc in ctx.remaining_accounts.iter() {
                if acc.key() == *player_pubkey {
                    if let Ok(player_state) = Account::<PlayerGameState>::try_from(acc) {
                        if player_state.phase2_requirement_met {
                            purge_players.push(*player_pubkey);
                        }
                    }
                    break;
                }
            }
        }

        require!(purge_players.len() > 0, ErrorCode::NoPurgePlayersFound);

        let share_per_player = player_share_total
            .checked_div(purge_players.len() as u64)
            .ok_or(ErrorCode::InvalidCalculation)?;

        // Transfer platform fee to admin
        **game.to_account_info().try_borrow_mut_lamports()? -= platform_fee;
        **ctx.accounts.admin.to_account_info().try_borrow_mut_lamports()? += platform_fee;

        // Distribute shares to purge players
        for player_pubkey in &purge_players {
            for acc in ctx.remaining_accounts.iter() {
                if acc.key() == *player_pubkey {
                    **game.to_account_info().try_borrow_mut_lamports()? -= share_per_player;
                    **acc.try_borrow_mut_lamports()? += share_per_player;
                    break;
                }
            }
        }

        game.status = GameStatus::Completed;
        game.platform_fee_collected = platform_fee;

        emit!(GameClosedNoReady {
            game_id: game.game_id,
            platform_fee,
            purge_players: purge_players.len() as u8,
            share_per_player,
        });

        Ok(())
    }
}

// ✅ Helper function to count players eligible for Phase 3 (those who met phase 2 requirements)
fn count_eligible_players_for_phase3<'info>(remaining_accounts: &'info [AccountInfo<'info>], game: &Game) -> Result<u8> {
    let mut count = 0u8;
    for account_info in remaining_accounts {
        if let Ok(player_state) = Account::<PlayerGameState>::try_from(account_info) {
            if player_state.game_id == game.game_id && player_state.phase2_requirement_met {
                count += 1;
            }
        }
    }
    Ok(count)
}

fn find_ready_player<'info>(remaining_accounts: &'info [AccountInfo<'info>], game: &Game) -> Result<Pubkey> {
    for account_info in remaining_accounts {
        if let Ok(ready_state) = Account::<Phase3ReadyState>::try_from(account_info) {
            if ready_state.ready && ready_state.game_id == game.game_id {
                return Ok(ready_state.player);
            }
        }
    }
    Err(ErrorCode::ReadyPlayerNotFound.into())
}

// ==================== ACCOUNTS ====================

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(init, payer = authority, space = 8 + 8 + 8 + 32, seeds = [b"game_registry"], bump)]
    pub game_registry: Account<'info, GameRegistry>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct CreateGame<'info> {
    #[account(init, payer = creator, space = 8 + 8 + 64 + 32 + 8 + 1 + 1 + 8 + 8 + 1 + 8 + (32 * 100) + 1 + (32 * 100) + 1 + 8 + 8 + 8 + 24 + 1 + 1 + 8 + 8 + 1 + 1 + 33 + 8, seeds = [b"game", game_registry.game_count.to_le_bytes().as_ref()], bump)]
    pub game: Account<'info, Game>,
    #[account(mut, seeds = [b"game_registry"], bump)]
    pub game_registry: Account<'info, GameRegistry>,
    #[account(mut)]
    pub creator: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct EnterGame<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    #[account(mut)]
    pub player: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct StartGame<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub creator: Signer<'info>,
}

#[derive(Accounts)]
pub struct CreatorCancelGame<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub creator: Signer<'info>,
}

#[derive(Accounts)]
pub struct ClaimRefund<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    #[account(mut)]
    pub player: Signer<'info>,
}

// ✅ NOUĂ - Account struct pentru force_refund
#[derive(Accounts)]
pub struct ForceRefund<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    #[account(mut)]
    pub player: Signer<'info>,
}

#[derive(Accounts)]
pub struct InitializePlayerState<'info> {
    #[account(init, payer = player, space = 8 + 32 + 8 + 8 + 8 + 8 + 1 + 40 + 1 + 1 + (33 * 10) + 1 + 1 + 1, seeds = [b"player_state", game.game_id.to_le_bytes().as_ref(), player.key().as_ref()], bump)]
    pub player_state: Account<'info, PlayerGameState>,
    pub game: Account<'info, Game>,
    #[account(mut)]
    pub player: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct InitializePoolState<'info> {
    #[account(init, payer = authority, space = 8 + 8 + 8 + 8 + 8 + 8 + 8 + 4 + 1 + 1 + 8, seeds = [b"pool_state", game.game_id.to_le_bytes().as_ref()], bump)]
    pub pool_state: Account<'info, GamePoolState>,
    pub game: Account<'info, Game>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct SubmitAllocations<'info> {
    #[account(mut)]
    pub player_state: Account<'info, PlayerGameState>,
    #[account(mut)]
    pub pool_state: Account<'info, GamePoolState>,
    pub game: Account<'info, Game>,
    pub player: Signer<'info>,
}

#[derive(Accounts)]
pub struct ClaimRewards<'info> {
    #[account(mut)]
    pub player_state: Account<'info, PlayerGameState>,
    pub pool_state: Account<'info, GamePoolState>,
    pub game: Account<'info, Game>,
    pub player: Signer<'info>,
}

#[derive(Accounts)]
pub struct ClaimPhaseEndRewards<'info> {
    #[account(mut)]
    pub player_state: Account<'info, PlayerGameState>,
    pub pool_state: Account<'info, GamePoolState>,
    pub game: Account<'info, Game>,
    pub player: Signer<'info>,
}

#[derive(Accounts)]
pub struct AdvancePhase<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub caller: Signer<'info>,
}

#[derive(Accounts)]
#[instruction(opponent_key: Pubkey, timestamp: i64)]
pub struct CreateChallenge<'info> {
    #[account(init, payer = challenger, space = 8 + 8 + 8 + 32 + 32 + 8 + 1 + 1 + 8 + 9 + 9 + 33 + 1, seeds = [b"challenge", game.game_id.to_le_bytes().as_ref(), challenger.key().as_ref(), opponent_key.as_ref(), timestamp.to_le_bytes().as_ref()], bump)]
    pub challenge: Account<'info, Challenge>,
    pub game: Account<'info, Game>,
    pub player_state: Account<'info, PlayerGameState>,
    #[account(mut)]
    pub challenger: Signer<'info>,
    /// CHECK: Validated in instruction
    pub opponent: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct RespondChallenge<'info> {
    #[account(mut)]
    pub challenge: Account<'info, Challenge>,
    pub game: Account<'info, Game>,
    pub opponent_state: Account<'info, PlayerGameState>,
    pub opponent: Signer<'info>,
}

#[derive(Accounts)]
pub struct ReadyForGame<'info> {
    #[account(mut)]
    pub challenge: Account<'info, Challenge>,
    pub player: Signer<'info>,
}

#[derive(Accounts)]
pub struct StartMiniGame<'info> {
    #[account(mut)]
    pub challenge: Account<'info, Challenge>,
    pub player: Signer<'info>,
}

#[derive(Accounts)]
pub struct ClaimMiniGameWin<'info> {
    #[account(mut)]
    pub challenge: Account<'info, Challenge>,
    pub game: Account<'info, Game>,
    #[account(mut)]
    pub winner_state: Account<'info, PlayerGameState>,
    #[account(mut)]
    pub loser_state: Account<'info, PlayerGameState>,
    pub claimer: Signer<'info>,
}

#[derive(Accounts)]
pub struct AdvanceToPhase3<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub caller: Signer<'info>,
}

#[derive(Accounts)]
pub struct MarkReadyPhase3<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    #[account(init_if_needed, payer = player, space = Phase3ReadyState::SIZE, seeds = [b"phase3_ready", game.game_id.to_le_bytes().as_ref(), player.key().as_ref()], bump)]
    pub ready_state: Account<'info, Phase3ReadyState>,
    #[account(mut)]
    pub player: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct StartPhase3Game<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub caller: Signer<'info>,
}

#[derive(Accounts)]
pub struct SubmitPhase3Winner<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub submitter: Signer<'info>,
}

#[derive(Accounts)]
pub struct ClaimPhase3Prize<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    #[account(mut)]
    pub winner: Signer<'info>,
}

#[derive(Accounts)]
pub struct ClaimPlatformFee<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    #[account(mut)]
    pub admin: Signer<'info>,
}

// ==================== ADMIN ACCOUNTS ====================

#[derive(Accounts)]
pub struct AdminStartGame<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub game_registry: Account<'info, GameRegistry>,
    pub admin: Signer<'info>,
}

#[derive(Accounts)]
pub struct AdminAdvancePhase<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub game_registry: Account<'info, GameRegistry>,
    pub admin: Signer<'info>,
}

#[derive(Accounts)]
pub struct AdminClosePurgeNoReady<'info> {
    #[account(mut)]
    pub game: Account<'info, Game>,
    pub game_registry: Account<'info, GameRegistry>,
    #[account(mut)]
    pub admin: Signer<'info>,
}

// ==================== STRUCTS ====================

#[account]
pub struct GameRegistry {
    pub game_count: u64,
    pub total_games_created: u64,
    pub admin: Pubkey, // ✅ Admin address
}

#[account]
pub struct Game {
    pub game_id: u64,
    pub name: String,
    pub creator: Pubkey,
    pub entry_fee: u64,
    pub max_players: u8,
    pub current_players: u8,
    pub start_time: i64,
    pub expire_time: i64,
    pub status: GameStatus,
    pub prize_pool: u64,
    pub players: Vec<Pubkey>,
    pub game_started: bool,
    pub refunded_players: Vec<Pubkey>,
    pub current_phase: u8,
    pub phase_start_time: i64,
    pub phase_end_time: i64,
    pub phase_advance_deadline: i64,
    pub phases: PhaseDurations,
    pub phase2_required_games: u8,
    pub phase2_max_games_per_opponent: u8,
    pub phase3_ready_deadline: i64,
    pub phase3_extended_deadline: i64,
    pub phase3_players_ready: u8,
    pub phase3_started: bool,
    pub phase3_winner: Option<Pubkey>,
    pub phase3_prize_claimed: bool,
    pub platform_fee_collected: u64,
}

impl Game {
    pub fn calculate_phase2_requirements(&self) -> (u8, u8) {
        let total_players = self.max_players as f64;
        let base_requirement = (total_players.log2().floor() as u8) + 2;
        let phase2_hours = self.phases.phase2_duration as f64 / 3600.0;
        let time_multiplier = if phase2_hours >= 4.0 { 1.2 } else if phase2_hours >= 2.0 { 1.0 } else { 0.8 };
        let adjusted_requirement = (base_requirement as f64 * time_multiplier).floor() as u8;
        let required_games = adjusted_requirement.max(3).min(10);
        let max_per_opponent = if total_players <= 5.0 { 2 } else if total_players <= 20.0 { 3 } else if total_players <= 50.0 { 2 } else { 1 };
        (required_games, max_per_opponent)
    }
}

#[account]
pub struct PlayerGameState {
    pub player: Pubkey,
    pub game_id: u64,
    pub virtual_balance: u64,
    pub total_earned: u64,
    pub last_claim_time: i64,
    pub has_active_allocation: bool,
    pub allocations: ResourceAllocations,
    pub phase2_games_played: u8,
    pub phase2_games_won: u8,
    pub phase2_opponents_played: Vec<OpponentRecord>,
    pub phase2_requirement_met: bool,
    pub phase2_penalty_applied: bool,
    pub phase3_prize_claimed: bool,
}

impl PlayerGameState {
    pub fn can_challenge_opponent(&self, opponent: &Pubkey, max_games_per_opponent: u8) -> bool {
        let games_against_opponent = self.phase2_opponents_played.iter().find(|record| record.opponent == *opponent).map(|record| record.games_count).unwrap_or(0);
        games_against_opponent < max_games_per_opponent
    }

    pub fn record_game_played(&mut self, opponent: &Pubkey, won: bool) -> Result<()> {
        self.phase2_games_played += 1;
        if won { self.phase2_games_won += 1; }
        if let Some(record) = self.phase2_opponents_played.iter_mut().find(|r| r.opponent == *opponent) {
            record.games_count += 1;
        } else {
            if self.phase2_opponents_played.len() < 10 {
                self.phase2_opponents_played.push(OpponentRecord { opponent: *opponent, games_count: 1 });
            }
        }
        Ok(())
    }

    pub fn check_phase2_requirement(&self, required_games: u8) -> bool {
        let min_games = ((required_games as f64) * 0.8).ceil() as u8;
        self.phase2_games_played >= min_games
    }
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct OpponentRecord {
    pub opponent: Pubkey,
    pub games_count: u8,
}

#[account]
pub struct GamePoolState {
    pub game_id: u64,
    pub mining_pool_total: u64,
    pub farming_pool_total: u64,
    pub trading_pool_total: u64,
    pub research_pool_total: u64,
    pub social_pool_total: u64,
    pub social_pool_participants: u32,
    pub farming_season: u8,
    pub trading_market_state: u8,
    pub last_event_time: i64,
}

#[account]
pub struct Challenge {
    pub challenge_id: u64,
    pub game_id: u64,
    pub challenger: Pubkey,
    pub opponent: Pubkey,
    pub bet_amount: u64,
    pub game_type: MiniGameType,
    pub status: ChallengeStatus,
    pub created_at: i64,
    pub accepted_at: Option<i64>,
    pub game_started_at: Option<i64>,
    pub winner: Option<Pubkey>,
    pub opponent_decline_count: u8,
}

#[account]
pub struct Phase3ReadyState {
    pub game_id: u64,
    pub player: Pubkey,
    pub ready: bool,
    pub marked_ready_at: i64,
    pub bump: u8,
}

impl Phase3ReadyState {
    pub const SIZE: usize = 8 + 8 + 32 + 1 + 8 + 1;
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Default)]
pub struct ResourceAllocations {
    pub mining: u64,
    pub farming: u64,
    pub trading: u64,
    pub research: u64,
    pub social: u64,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct PhaseDurations {
    pub phase1_duration: u64,
    pub phase2_duration: u64,
    pub phase3_duration: u64,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq)]
pub enum GameStatus {
    WaitingForPlayers,
    ReadyToStart,
    InProgress,
    Completed,
    Cancelled,
    Expired,
    ExpiredWithPenalty,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq)]
pub enum ChallengeStatus {
    Pending,
    Accepted,
    BothReady,
    InProgress,
    Completed,
    Expired,
    ForcedAccept,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq)]
pub enum MiniGameType {
    CryptoTrivia,
    RockPaperScissors,
    SpeedTrading,
    MemeBattle,
}

// ==================== EVENTS ====================

#[event]
pub struct GameCreated {
    pub game_id: u64,
    pub creator: Pubkey,
    pub entry_fee: u64,
    pub max_players: u8,
    pub start_time: i64,
    pub phase2_required_games: u8,
    pub phase2_max_games_per_opponent: u8,
}

#[event]
pub struct PlayerJoined {
    pub game_id: u64,
    pub player: Pubkey,
    pub current_players: u8,
}

#[event]
pub struct GameStarted {
    pub game_id: u64,
    pub start_time: i64,
    pub phase1_end_time: i64,
}

#[event]
pub struct GameCancelled {
    pub game_id: u64,
    pub cancelled_at: i64,
}

#[event]
pub struct RefundClaimed {
    pub game_id: u64,
    pub player: Pubkey,
    pub amount: u64,
}

#[event]
pub struct ForcedRefundClaimed {
    pub game_id: u64,
    pub player: Pubkey,
    pub amount: u64,
}

#[event]
pub struct GameExpiredWithPenalty {
    pub game_id: u64,
    pub expired_at: i64,
    pub reason: String,
}

#[event]
pub struct PhaseAdvanced {
    pub game_id: u64,
    pub new_phase: u8,
    pub phase_end_time: i64,
}

#[event]
pub struct ChallengeCreated {
    pub challenge_id: u64,
    pub game_id: u64,
    pub challenger: Pubkey,
    pub opponent: Pubkey,
    pub bet_amount: u64,
}

#[event]
pub struct MiniGameCompleted {
    pub challenge_id: u64,
    pub winner: Pubkey,
    pub loser: Pubkey,
    pub bet_amount: u64,
}

#[event]
pub struct Phase2PenaltyApplied {
    pub player: Pubkey,
    pub games_played: u8,
    pub required_games: u8,
    pub penalty_amount: u64,
}

#[event]
pub struct Phase3WinnerDeclared {
    pub game_id: u64,
    pub winner: Pubkey,
    pub prize_amount: u64,
}

#[event]
pub struct Phase3PrizeClaimed {
    pub game_id: u64,
    pub winner: Pubkey,
    pub amount: u64,
}

// ✅ ADMIN EVENT
#[event]
pub struct GameClosedNoReady {
    pub game_id: u64,
    pub platform_fee: u64,
    pub purge_players: u8,
    pub share_per_player: u64,
}

// ==================== ERROR CODES ====================

#[error_code]
pub enum ErrorCode {
    #[msg("Invalid max players")]
    InvalidMaxPlayers,
    #[msg("Invalid entry fee")]
    InvalidEntryFee,
    #[msg("Invalid start time")]
    InvalidStartTime,
    #[msg("Invalid game duration")]
    InvalidGameDuration,
    #[msg("Game is not open")]
    GameNotOpen,
    #[msg("Game already started")]
    GameAlreadyStarted,
    #[msg("Game is full")]
    GameFull,
    #[msg("Player already joined")]
    AlreadyJoined,
    #[msg("Game expired")]
    GameExpired,
    #[msg("Not the creator")]
    NotCreator,
    #[msg("Not enough players (minimum 3 required)")]
    NotEnoughPlayers,
    #[msg("Game not started")]
    GameNotStarted,
    #[msg("Game not cancelled")]
    GameNotCancelled,
    #[msg("Player not in game")]
    NotInGame,
    #[msg("Already refunded")]
    AlreadyRefunded,
    #[msg("Invalid allocation total")]
    InvalidAllocation,
    #[msg("Invalid phase")]
    InvalidPhase,
    #[msg("Phase not ended")]
    PhaseNotEnded,
    #[msg("Not authorized to advance")]
    NotAuthorizedToAdvance,
    #[msg("Insufficient balance")]
    InsufficientBalance,
    #[msg("Opponent not in game")]
    OpponentNotInGame,
    #[msg("Cannot challenge self")]
    CannotChallengeSelf,
    #[msg("Invalid challenge status")]
    InvalidChallengeStatus,
    #[msg("Not challenge opponent")]
    NotChallengeOpponent,
    #[msg("Not challenge participant")]
    NotChallengeParticipant,
    #[msg("Invalid winner")]
    InvalidWinner,
    #[msg("Maximum games per opponent reached")]
    MaxGamesPerOpponentReached,
    #[msg("Phase 2 requirement not met")]
    Phase2RequirementNotMet,
    #[msg("Only creator can advance before 5 minutes")]
    OnlyCreatorCanAdvanceEarly,
    #[msg("Phase 3 already started")]
    Phase3AlreadyStarted,
    #[msg("Ready deadline expired")]
    ReadyDeadlineExpired,
    #[msg("Ready period not expired yet")]
    ReadyPeriodNotExpired,
    #[msg("Ready player not found")]
    ReadyPlayerNotFound,
    #[msg("No platform fee to collect")]
    NoFeeToCollect,
    #[msg("Unauthorized")]
    Unauthorized,
    #[msg("Phase 3 not started")]
    Phase3NotStarted,
    #[msg("Winner already declared")]
    WinnerAlreadyDeclared,
    #[msg("No winner declared")]
    NoWinnerDeclared,
    #[msg("Not the winner")]
    NotWinner,
    #[msg("No prize to collect")]
    NoPrizeToCollect,
    #[msg("Game not completed")]
    GameNotCompleted,
    #[msg("Already claimed")]
    AlreadyClaimed,
    #[msg("Invalid calculation")]
    InvalidCalculation,
    #[msg("Math overflow")]
    MathOverflow,
    // ✅ NOI ERROR CODES
    #[msg("Start window expired (30 minutes passed since start_time)")]
    StartWindowExpired,
    #[msg("Cancel window expired (30 minutes passed since start_time)")]
    CancelWindowExpired,
    #[msg("Refund not yet available (must wait 30 minutes after start_time)")]
    RefundNotYetAvailable,
    #[msg("Invalid refund condition")]
    InvalidRefundCondition,
    #[msg("Creator forfeited funds by not fulfilling obligations")]
    CreatorForfeitedFunds,
    // ✅ ADMIN ERROR CODES
    #[msg("Not admin")]
    NotAdmin,
    #[msg("Some players are ready for Phase 3")]
    SomePlayersReady,
    #[msg("No purge players found")]
    NoPurgePlayersFound,
}