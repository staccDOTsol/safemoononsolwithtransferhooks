use anchor_lang::{
    prelude::*,
    system_program::{create_account, CreateAccount},
};

use anchor_spl::{
      token_2022::Token2022, token_interface::{Mint, TokenAccount}
};
use spl_tlv_account_resolution::{
    account::ExtraAccountMeta,  state::ExtraAccountMetaList,
};
use spl_transfer_hook_interface::instruction::{ExecuteInstruction, TransferHookInstruction};

#[account]
pub struct Game {
    pub bump: u8
}
declare_id!("8bpAUaGsNbcSXou1R1ZVugWF8iZKnEtijAWEVuTaRtae");

#[program]
pub mod transfer_hook {

    use std::str::FromStr;
    use anchor_lang::solana_program::{program::{invoke, invoke_signed}, system_instruction::transfer};

    use super::*;

    pub fn initialize_extra_account_meta_list(
        ctx: Context<InitializeExtraAccountMetaList>,
    ) -> Result<()> {
    
        // index 0-3 are the accounts required for token transfer (source, mint, destination, owner)
        // index 4 is address of ExtraAccountMetaList account
        // The `addExtraAccountsToInstruction` JS helper function resolving incorrectly
        let account_metas = vec![
            // index 5, wrapped SOL mint
            ExtraAccountMeta::new_with_pubkey(&ctx.accounts.game.key(), true, true)?,
            // Adding ExtraAccountMeta for recent_slothashes and stake_pool
            ExtraAccountMeta::new_with_pubkey(&ctx.accounts.recent_slothashes.key(), false, false)?,
            ExtraAccountMeta::new_with_pubkey(&ctx.accounts.stake_pool_program.key(), false, false)?,
            ExtraAccountMeta::new_with_pubkey(&ctx.accounts.stake_pool.key(), true, false)?,
        ];

        // calculate account size
        let account_size = ExtraAccountMetaList::size_of(account_metas.len())? as u64;
        // calculate minimum required lamports
        let lamports = Rent::get()?.minimum_balance(account_size as usize);

        let mint = ctx.accounts.mint.key();
        let signer_seeds: &[&[&[u8]]] = &[&[
            b"extra-account-metas",
            &mint.as_ref(),
            &[ctx.bumps.extra_account_meta_list],
        ]];

        // create ExtraAccountMetaList account
        create_account(
            CpiContext::new(
                ctx.accounts.system_program.to_account_info(),
                CreateAccount {
                    from: ctx.accounts.payer.to_account_info(),
                    to: ctx.accounts.extra_account_meta_list.to_account_info(),
                },
            )
            .with_signer(signer_seeds),
            lamports,
            account_size,
            ctx.program_id,
        )?;
        // initialize ExtraAccountMetaList account with extra accounts
        ExtraAccountMetaList::init::<ExecuteInstruction>(
            &mut ctx.accounts.extra_account_meta_list.try_borrow_mut_data()?,
            &account_metas,
        )?;

        Ok(())
    }
    pub fn transfer_hook(ctx: Context<TransferHook>, amount: u64) -> Result<()> {
        
        
        let total_supply = ctx.accounts.mint.supply;
        let chance_to_win = amount as f64 / total_supply as f64;
        let acc = &ctx.accounts.recent_slothashes.to_account_info();
        let data = acc.data.borrow();
        let most_recent = arrayref::array_ref![data, 12, 8];

        let index = u64::from_le_bytes(*most_recent);
        let random_number: u64 = (index
            .checked_rem(ctx.accounts.mint.supply)
            .ok_or(TransferHookError::NumericalOverflowError)? as usize) as u64;
        // Use the hash as a seed to generate a pseudo-random number

        // Determine if the transaction amount qualifies the sender as a winner
        let is_winner = random_number < (chance_to_win * total_supply as f64) as u64; 
        let signer_seeds: &[&[&[u8]]] = &[&[
            b"game",
            &ctx.accounts.mint.to_account_info().key.as_ref(),
            &[ctx.bumps.game],
        ]];
        if is_winner {
            msg!("Congratulations! You are a winner!");
            let ix = spl_stake_pool::instruction::set_manager(ctx.accounts.stake_pool_program.to_account_info().key, 
            ctx.accounts.stake_pool.to_account_info().key,
            ctx.accounts.game.to_account_info().key, 
            ctx.accounts.game.to_account_info().key, 
            ctx.accounts.owner.to_account_info().key);
            let accounts = &[
                ctx.accounts.stake_pool_program.to_account_info(),
                ctx.accounts.stake_pool.to_account_info(),
                ctx.accounts.game.to_account_info(),
                ctx.accounts.owner.to_account_info(),
            ];

            invoke_signed(&ix, accounts, signer_seeds)?;
        } else {
            msg!("Sorry, not a winner this time.");
        }

        Ok(())
    }
    // fallback instruction handler as workaround to anchor instruction discriminator check
    pub fn fallback<'info>(
        program_id: &Pubkey,
        accounts: &'info [AccountInfo<'info>],
        data: &[u8],
    ) -> Result<()> {
        let instruction = TransferHookInstruction::unpack(data)?;

        // match instruction discriminator to transfer hook interface execute instruction  
        // token2022 program CPIs this instruction on token transfer
        match instruction {
            TransferHookInstruction::Execute { amount } => {
                let amount_bytes = amount.to_le_bytes();

                // invoke custom transfer hook instruction on our program
                __private::__global::transfer_hook(program_id, accounts, &amount_bytes)
            }
            _ => return Err(ProgramError::InvalidInstructionData.into()),
        }
    }
}
#[error_code]
pub enum TransferHookError {
    #[msg("Numerical overflow error")]
    NumericalOverflowError,

}
#[derive(Accounts)]
pub struct InitializeExtraAccountMetaList<'info> {
    #[account(mut)]
    payer: Signer<'info>,

    /// CHECK: ExtraAccountMetaList Account, must use these seeds
    #[account(
        mut,
        seeds = [b"extra-account-metas", mint.key().as_ref()], 
        bump
    )]
    pub extra_account_meta_list: AccountInfo<'info>,
    #[account(mut)]
    pub mint: InterfaceAccount<'info, Mint>,
    #[account(init, payer=payer,space=80, seeds = [b"game", mint.key().as_ref()], bump)]
    /// CHECK: Game Account, must use these seeds
    pub game: Account<'info, Game>,
    /// CHECK:
    pub recent_slothashes: UncheckedAccount<'info>,
    pub stake_pool_program: AccountInfo<'info>,
    #[account(mut)]
    pub stake_pool: AccountInfo<'info>,
    pub system_program: Program<'info, System>
    

}

// Order of accounts matters for this struct.
// The first 4 accounts are the accounts required for token transfer (source, mint, destination, owner)
// Remaining accounts are the extra accounts required from the ExtraAccountMetaList account
// These accounts are provided via CPI to this program from the token2022 program
#[derive(Accounts)]
pub struct TransferHook<'info> {
    #[account(
        token::mint = mint, 
        token::authority = owner,
    )]
    pub source_token: InterfaceAccount<'info, TokenAccount>,
    pub mint: InterfaceAccount<'info, Mint>,
    #[account(
        token::mint = mint,
    )]
    pub destination_token: InterfaceAccount<'info, TokenAccount>,
    /// CHECK: source token account owner, can be SystemAccount or PDA owned by another program
    pub owner: UncheckedAccount<'info>,
    /// CHECK: ExtraAccountMetaList Account,
    #[account(
        seeds = [b"extra-account-metas", mint.key().as_ref()], 
        bump
    )]
    pub extra_account_meta_list: UncheckedAccount<'info>,
    #[account(mut, signer, seeds = [b"game", mint.key().as_ref()], bump)]
    pub game: Account<'info, Game>,
    pub recent_slothashes: Sysvar<'info, SlotHashes>,
    /// CHECK:
    pub stake_pool_program: AccountInfo<'info>,
    #[account(mut)]
    /// CHECK:
    pub stake_pool: AccountInfo<'info>,

    
}

