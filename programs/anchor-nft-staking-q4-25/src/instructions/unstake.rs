use anchor_lang::prelude::*;
use mpl_core::{
    instructions::{RemovePluginV1CpiBuilder, UpdatePluginV1CpiBuilder},
    types::{FreezeDelegate, Plugin, PluginType},
    ID as CORE_PROGRAM_ID,
};

use crate::{
    errors::StakeError,
    state::{StakeAccount, StakeConfig, UserAccount},
};

#[derive(Accounts)]
pub struct Unstake<'info> {
    #[account(mut)]
    pub user: Signer<'info>,

    #[account(
        mut,
        constraint = asset.owner == &CORE_PROGRAM_ID @ StakeError::InvalidAsset,
        constraint = !asset.data_is_empty() @ StakeError::AssetNotInitialized
    )]
    /// CHECK: Verified by mpl-core constraints
    pub asset: UncheckedAccount<'info>,

    #[account(
        mut,
        constraint = collection.owner == &CORE_PROGRAM_ID @ StakeError::InvalidCollection,
        constraint = !collection.data_is_empty() @ StakeError::CollectionNotInitialized
    )]
    /// CHECK: Verified by mpl-core constraints
    pub collection: UncheckedAccount<'info>,

    #[account(
        mut,
        close = user,
        seeds = [b"stake", config.key().as_ref(), asset.key().as_ref()],
        bump = stake_account.bump,
        constraint = stake_account.owner == user.key() @ StakeError::NotOwner,
        constraint = stake_account.mint == asset.key() @ StakeError::InvalidAsset,
    )]
    pub stake_account: Account<'info, StakeAccount>,

    #[account(
        seeds = [b"config".as_ref()],
        bump = config.bump,
    )]
    pub config: Account<'info, StakeConfig>,

    #[account(
        mut,
        seeds = [b"user".as_ref(), user.key().as_ref()],
        bump = user_account.bump,
    )]
    pub user_account: Account<'info, UserAccount>,

    #[account(address = CORE_PROGRAM_ID)]
    /// CHECK: Verified by address constraint
    pub core_program: UncheckedAccount<'info>,

    pub system_program: Program<'info, System>,
}

impl<'info> Unstake<'info> {
    pub fn unstake(&mut self) -> Result<()> {
        let clock = Clock::get()?;
        let current_time = clock.unix_timestamp;
        let staked_at = self.stake_account.staked_at;
        // Use user's individual freeze period or fallback to global config
        let freeze_period_days = if self.user_account.freeze_period > 0 {
            self.user_account.freeze_period
        } else {
            self.config.freeze_period
        };
        let freeze_period_seconds = (freeze_period_days as i64) * 24 * 60 * 60;

        // Check if freeze period has passed (time_elapsed > freeze_period, not >=)
        // Special case: if freeze_period is 0, allow immediate unstaking
        let time_elapsed = current_time - staked_at;
        require!(
            time_elapsed > freeze_period_seconds || freeze_period_seconds == 0,
            StakeError::FreezePeriodNotPassed
        );

        let days_staked = (time_elapsed / (24 * 60 * 60)) as u32;
        let points_earned = days_staked.saturating_mul(self.config.points_per_stake as u32);
        let points_to_add = if points_earned == 0 {
            self.config.points_per_stake as u32
        } else {
            points_earned
        };

        let config_key = self.config.key();
        let asset_key = self.asset.key();
        let bump = self.stake_account.bump;

        self.thaw_and_remove_plugin(config_key, asset_key, bump)?;

        self.user_account.amount_of_stakes = self.user_account.amount_of_stakes.saturating_sub(1);
        self.user_account.accumulating_points = self.user_account.accumulating_points.saturating_add(points_to_add);

        Ok(())
    }

    #[inline(never)]
    fn thaw_and_remove_plugin(
        &self,
        config_key: Pubkey,
        asset_key: Pubkey,
        bump: u8,
    ) -> Result<()> {
        let signer_seeds: &[&[&[u8]]] = &[&[
            b"stake",
            config_key.as_ref(),
            asset_key.as_ref(),
            &[bump],
        ]];

        UpdatePluginV1CpiBuilder::new(&self.core_program.to_account_info())
            .asset(&self.asset.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.user.to_account_info())
            .authority(Some(&self.stake_account.to_account_info()))
            .system_program(&self.system_program.to_account_info())
            .plugin(Plugin::FreezeDelegate(FreezeDelegate { frozen: false }))
            .invoke_signed(signer_seeds)?;

        RemovePluginV1CpiBuilder::new(&self.core_program.to_account_info())
            .asset(&self.asset.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.user.to_account_info())
            .authority(Some(&self.user.to_account_info()))
            .system_program(&self.system_program.to_account_info())
            .plugin_type(PluginType::FreezeDelegate)
            .invoke()?;

        Ok(())
    }
}
