use soroban_sdk::{contract, contractimpl, Address, Env, Symbol, token};

#[contract]
pub struct WaveTreasury;

#[contractimpl]
impl WaveTreasury {
    pub fn initialize(env: Env, admin: Address, token: Address) {
        admin.require_auth();
        env.storage().instance().set(&Symbol::new(&env, "admin"), &admin);
        env.storage().instance().set(&Symbol::new(&env, "token"), &token);
    }

    pub fn fund_wave(env: Env, wave_escrow: Address, amount: i128) {
        let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
        admin.require_auth();

        let budget_ceiling: i128 = env.storage().instance().get(&Symbol::new(&env, "budget_ceiling")).unwrap_or(i128::MAX);
        assert!(amount <= budget_ceiling, "exceeds budget ceiling");

        let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
        let client = token::Client::new(&env, &token);
        client.transfer(&env.current_contract_address(), &wave_escrow, &amount);
    }

    pub fn set_budget_ceiling(env: Env, ceiling: i128) {
        let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
        admin.require_auth();
        env.storage().instance().set(&Symbol::new(&env, "budget_ceiling"), &ceiling);
    }

    pub fn withdraw(env: Env, to: Address, amount: i128) {
        let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
        admin.require_auth();

        let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
        let client = token::Client::new(&env, &token);
        client.transfer(&env.current_contract_address(), &to, &amount);
    }
}
