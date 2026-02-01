use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct UserAccount {
    pub accumulating_points: u32,
    pub amount_of_stakes: u8,
    pub freeze_period: u32,
    pub max_stake: u8,
    pub bump: u8,
}
