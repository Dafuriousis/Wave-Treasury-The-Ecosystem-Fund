# Wave Treasury

The Wave Treasury is the central financial vault of the Wave program ecosystem. It holds the total ecosystem budget and is responsible for dripping funds into individual Wave Escrow contracts according to a governance-controlled schedule. Unlike a Wave Escrow — which is scoped to a single wave's lifecycle — the Treasury is a long-lived, persistent contract that persists across all waves.

---

## Architecture Overview

```
                        ┌─────────────────────┐
                        │     DAO / Admin      │
                        │  (Governance Layer)  │
                        └────────┬────────────┘
                                 │ require_auth()
                                 ▼
                        ┌─────────────────────┐
                        │    Wave Treasury     │
                        │  ┌───────────────┐  │
                        │  │  Token Vault  │  │  ◄── Holds ecosystem funds
                        │  │  (SEP-41)     │  │
                        │  └───────────────┘  │
                        │  ┌───────────────┐  │
                        │  │Budget Ceiling │  │  ◄── Per-wave cap
                        │  └───────────────┘  │
                        └────────┬────────────┘
                                 │ fund_wave()
                    ┌────────────┼────────────┐
                    ▼            ▼            ▼
             ┌──────────┐ ┌──────────┐ ┌──────────┐
             │  Wave 1  │ │  Wave 2  │ │  Wave N  │
             │  Escrow  │ │  Escrow  │ │  Escrow  │
             └──────────┘ └──────────┘ └──────────┘
```

The Treasury sits between the DAO and the individual Wave Escrows. The DAO controls when and how much capital flows into each wave. The Treasury enforces the budget ceiling as a hard cap before any transfer is executed.

---

## Storage Layout

All state is stored in Soroban's `instance` storage, which is tied to the contract's lifetime.

| Key              | Type      | Description                                      |
|------------------|-----------|--------------------------------------------------|
| `admin`          | `Address` | The DAO or multisig that controls the treasury   |
| `token`          | `Address` | The SEP-41 token contract used for all transfers |
| `budget_ceiling` | `i128`    | Maximum tokens any single wave can receive       |

---

## Functions

### `initialize(admin, token)`

Sets up the treasury with an admin address and the token contract it will use for all fund movements. Must be called once after deployment.

```rust
pub fn initialize(env: Env, admin: Address, token: Address) {
    admin.require_auth();
    env.storage().instance().set(&Symbol::new(&env, "admin"), &admin);
    env.storage().instance().set(&Symbol::new(&env, "token"), &token);
}
```

- `admin` — the DAO, multisig, or governance contract that will control the treasury
- `token` — any SEP-41 compliant token (e.g., USDC, XLM-wrapped)
- The admin must sign the initialization transaction to prevent front-running

---

### `fund_wave(wave_escrow, amount)`

Transfers a specified amount from the Treasury to a Wave Escrow contract. This is the primary mechanism by which the ecosystem budget is distributed into active waves.

```rust
pub fn fund_wave(env: Env, wave_escrow: Address, amount: i128) {
    let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
    admin.require_auth();

    let budget_ceiling: i128 = env.storage().instance()
        .get(&Symbol::new(&env, "budget_ceiling"))
        .unwrap_or(i128::MAX);
    assert!(amount <= budget_ceiling, "exceeds budget ceiling");

    let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
    let client = token::Client::new(&env, &token);
    client.transfer(&env.current_contract_address(), &wave_escrow, &amount);
}
```

**Flow:**
1. Admin auth is verified — no unauthorized fund movement is possible
2. The requested `amount` is checked against the `budget_ceiling`
3. If valid, the token client executes a transfer from the Treasury to the target Wave Escrow

**Example usage (via Soroban CLI):**
```bash
soroban contract invoke \
  --id <TREASURY_CONTRACT_ID> \
  --source <ADMIN_SECRET_KEY> \
  -- fund_wave \
  --wave_escrow <WAVE_ESCROW_ADDRESS> \
  --amount 50000000000
```

---

### `set_budget_ceiling(ceiling)`

Sets the maximum amount of tokens that can be sent to any single Wave Escrow in one `fund_wave` call. This is a governance control to prevent any single wave from draining the treasury.

```rust
pub fn set_budget_ceiling(env: Env, ceiling: i128) {
    let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
    admin.require_auth();
    env.storage().instance().set(&Symbol::new(&env, "budget_ceiling"), &ceiling);
}
```

- If never set, the ceiling defaults to `i128::MAX` (effectively uncapped)
- Once set, all future `fund_wave` calls are bounded by this value
- Can be updated by the admin at any time to reflect governance decisions

**Example — set a ceiling of 500 tokens (7 decimal places):**
```bash
soroban contract invoke \
  --id <TREASURY_CONTRACT_ID> \
  --source <ADMIN_SECRET_KEY> \
  -- set_budget_ceiling \
  --ceiling 5000000000
```

---

### `withdraw(to, amount)`

Emergency function that allows the admin to pull funds out of the treasury to any address. Intended for governance-approved fund recovery or reallocation.

```rust
pub fn withdraw(env: Env, to: Address, amount: i128) {
    let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
    admin.require_auth();

    let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
    let client = token::Client::new(&env, &token);
    client.transfer(&env.current_contract_address(), &to, &amount);
}
```

- Bypasses the budget ceiling — intended for emergency or governance use only
- Should be protected by a DAO vote or multisig in production deployments
- Does not restrict the destination address — the admin is fully trusted here

---

## Security Model

The Treasury operates on a single-admin trust model. All mutating functions require `admin.require_auth()`, which means:

- The admin must cryptographically sign every transaction that moves funds
- No external contract or user can trigger fund movement without admin approval
- In production, the `admin` should be a DAO contract or multisig, not a single keypair

```
User/Attacker ──► fund_wave() ──► require_auth() ──► REJECTED (no admin sig)
DAO Contract  ──► fund_wave() ──► require_auth() ──► APPROVED ──► transfer()
```

---

## Token Standard

The Treasury uses the [Soroban token interface (SEP-41)](https://github.com/stellar/stellar-protocol/blob/master/ecosystem/sep-0041.md). Any compliant token can be used — the token address is set at initialization and cannot be changed.

```rust
let client = token::Client::new(&env, &token);
client.transfer(&env.current_contract_address(), &wave_escrow, &amount);
```

The Treasury contract must hold a token balance before `fund_wave` or `withdraw` can succeed. Fund the contract address directly using a standard token transfer before invoking these functions.

---

## Deployment

### Step 1: Build the Contract

```bash
# Install Rust and Soroban CLI if not already installed
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
cargo install --locked soroban-cli

# Add the wasm32 target
rustup target add wasm32-unknown-unknown

# Build the contract
cargo build --target wasm32-unknown-unknown --release

# Optimize the wasm (optional but recommended)
soroban contract optimize \
  --wasm target/wasm32-unknown-unknown/release/wave_treasury.wasm
```

### Step 2: Deploy to Testnet

```bash
# Set up your Soroban identity (first time only)
soroban keys generate deployer --network testnet

# Fund your account with testnet XLM
curl "https://friendbot.stellar.org?addr=$(soroban keys address deployer)"

# Deploy the contract
CONTRACT_ID=$(soroban contract deploy \
  --wasm target/wasm32-unknown-unknown/release/wave_treasury.wasm \
  --source deployer \
  --network testnet)

echo "Treasury Contract ID: $CONTRACT_ID"
```

### Step 3: Initialize the Treasury

```bash
# Set your admin address (could be a DAO contract or multisig)
ADMIN_ADDRESS=$(soroban keys address deployer)

# Use an existing token contract (e.g., testnet USDC)
# Or deploy your own test token
TOKEN_ADDRESS="CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC"

# Initialize the treasury
soroban contract invoke \
  --id $CONTRACT_ID \
  --source deployer \
  --network testnet \
  -- initialize \
  --admin $ADMIN_ADDRESS \
  --token $TOKEN_ADDRESS

echo "Treasury initialized successfully!"
```

### Step 4: Fund the Treasury

Before you can distribute funds, the treasury contract needs to hold tokens:

```bash
# Transfer tokens to the treasury contract
soroban contract invoke \
  --id $TOKEN_ADDRESS \
  --source deployer \
  --network testnet \
  -- transfer \
  --from $ADMIN_ADDRESS \
  --to $CONTRACT_ID \
  --amount 1000000000000  # 100,000 tokens (assuming 7 decimals)
```

---

## Usage Examples

### Example 1: Setting a Budget Ceiling

Prevent any single wave from receiving more than 10,000 tokens:

```bash
# Set ceiling to 10,000 tokens (with 7 decimals = 100,000,000,000)
soroban contract invoke \
  --id $CONTRACT_ID \
  --source deployer \
  --network testnet \
  -- set_budget_ceiling \
  --ceiling 100000000000

# Verify the ceiling was set
soroban contract invoke \
  --id $CONTRACT_ID \
  --network testnet \
  -- get_budget_ceiling
```

**Rust code equivalent:**
```rust
use soroban_sdk::{Env, Address};

// In your test or integration code
let ceiling: i128 = 100_000_000_000; // 10,000 tokens with 7 decimals
treasury_client.set_budget_ceiling(&ceiling);
```

---

### Example 2: Funding a Wave Escrow

Transfer 5,000 tokens to a Wave Escrow contract:

```bash
# Deploy or get the Wave Escrow contract address
WAVE_ESCROW_ADDRESS="CCQWERTYUIOPASDFGHJKLZXCVBNM1234567890ABCDEFGHIJKLMNOP"

# Fund the wave with 5,000 tokens (50,000,000,000 with 7 decimals)
soroban contract invoke \
  --id $CONTRACT_ID \
  --source deployer \
  --network testnet \
  -- fund_wave \
  --wave_escrow $WAVE_ESCROW_ADDRESS \
  --amount 50000000000

echo "Wave funded with 5,000 tokens"
```

**Rust integration example:**
```rust
use soroban_sdk::{testutils::Address as _, Address, Env};

#[test]
fn test_fund_wave() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract(admin.clone());
    let treasury_id = env.register_contract(None, WaveTreasury);
    
    let treasury_client = WaveTreasuryClient::new(&env, &treasury_id);
    let token_client = token::Client::new(&env, &token_id);

    // Initialize treasury
    treasury_client.initialize(&admin, &token_id);

    // Mint tokens to treasury
    token_client.mint(&treasury_id, &1_000_000_000_000);

    // Set budget ceiling
    treasury_client.set_budget_ceiling(&100_000_000_000);

    // Fund a wave escrow
    let wave_escrow = Address::generate(&env);
    treasury_client.fund_wave(&wave_escrow, &50_000_000_000);

    // Verify the transfer
    assert_eq!(token_client.balance(&wave_escrow), 50_000_000_000);
}
```

---

### Example 3: Emergency Withdrawal

In case of governance-approved fund reallocation:

```bash
# Withdraw 1,000 tokens to a recovery address
RECOVERY_ADDRESS="GDRECOVERYADDRESS1234567890ABCDEFGHIJKLMNOPQRSTUV"

soroban contract invoke \
  --id $CONTRACT_ID \
  --source deployer \
  --network testnet \
  -- withdraw \
  --to $RECOVERY_ADDRESS \
  --amount 10000000000  # 1,000 tokens

echo "Emergency withdrawal completed"
```

**Important:** The `withdraw` function bypasses the budget ceiling and should only be used for:
- Emergency fund recovery
- DAO-approved reallocations
- Treasury migration to a new contract

---

### Example 4: Checking Treasury Balance

```bash
# Get the treasury's token balance
soroban contract invoke \
  --id $TOKEN_ADDRESS \
  --network testnet \
  -- balance \
  --id $CONTRACT_ID
```

**Rust helper function:**
```rust
pub fn get_treasury_balance(env: &Env, treasury: &Address, token: &Address) -> i128 {
    let token_client = token::Client::new(env, token);
    token_client.balance(treasury)
}
```

---

## Integration Patterns

### Pattern 1: DAO-Controlled Treasury

```rust
use soroban_sdk::{contract, contractimpl, Address, Env};

#[contract]
pub struct DAO;

#[contractimpl]
impl DAO {
    /// DAO proposal execution that funds a wave
    pub fn execute_funding_proposal(
        env: Env,
        treasury: Address,
        wave_escrow: Address,
        amount: i128,
        proposal_id: u64
    ) {
        // Verify proposal passed governance vote
        Self::require_proposal_passed(&env, proposal_id);
        
        // Call treasury to fund the wave
        let treasury_client = WaveTreasuryClient::new(&env, &treasury);
        treasury_client.fund_wave(&wave_escrow, &amount);
        
        // Emit event
        env.events().publish(("proposal_executed",), (proposal_id, amount));
    }
    
    fn require_proposal_passed(env: &Env, proposal_id: u64) {
        // Implementation: check vote results from storage
        // panic!("proposal not passed") if failed
    }
}
```

---

### Pattern 2: Multi-Wave Funding Schedule

```rust
use soroban_sdk::{contracttype, Vec};

#[contracttype]
pub struct FundingSchedule {
    pub wave_escrow: Address,
    pub amount: i128,
    pub release_timestamp: u64,
}

pub fn execute_funding_schedule(
    env: &Env,
    treasury: &Address,
    schedule: Vec<FundingSchedule>
) {
    let treasury_client = WaveTreasuryClient::new(env, treasury);
    let current_time = env.ledger().timestamp();
    
    for item in schedule.iter() {
        if item.release_timestamp <= current_time {
            treasury_client.fund_wave(&item.wave_escrow, &item.amount);
        }
    }
}
```

---

### Pattern 3: Budget Tracking and Reporting

```rust
use soroban_sdk::{Map, Symbol};

pub struct TreasuryMonitor;

impl TreasuryMonitor {
    pub fn track_wave_funding(
        env: &Env,
        wave_id: Symbol,
        amount: i128
    ) {
        let key = Symbol::new(env, "wave_funding");
        let mut funding_map: Map<Symbol, i128> = env.storage()
            .persistent()
            .get(&key)
            .unwrap_or(Map::new(env));
        
        let current = funding_map.get(wave_id.clone()).unwrap_or(0);
        funding_map.set(wave_id, current + amount);
        
        env.storage().persistent().set(&key, &funding_map);
    }
    
    pub fn get_total_funded(env: &Env, wave_id: Symbol) -> i128 {
        let key = Symbol::new(env, "wave_funding");
        let funding_map: Map<Symbol, i128> = env.storage()
            .persistent()
            .get(&key)
            .unwrap_or(Map::new(env));
        
        funding_map.get(wave_id).unwrap_or(0)
    }
}
```

---

## Testing

### Unit Tests

Create a `tests` module in `src/wave_treasury.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{testutils::Address as _, token, Env};

    #[test]
    fn test_initialize() {
        let env = Env::default();
        env.mock_all_auths();

        let admin = Address::generate(&env);
        let token_id = env.register_stellar_asset_contract(admin.clone());
        let contract_id = env.register_contract(None, WaveTreasury);
        
        let client = WaveTreasuryClient::new(&env, &contract_id);
        client.initialize(&admin, &token_id);
        
        // Verify initialization succeeded
        // (In production, add getter functions to verify state)
    }

    #[test]
    fn test_fund_wave_within_ceiling() {
        let env = Env::default();
        env.mock_all_auths();

        let admin = Address::generate(&env);
        let token_id = env.register_stellar_asset_contract(admin.clone());
        let contract_id = env.register_contract(None, WaveTreasury);
        
        let client = WaveTreasuryClient::new(&env, &contract_id);
        let token_client = token::Client::new(&env, &token_id);

        // Initialize
        client.initialize(&admin, &token_id);
        
        // Mint tokens to treasury
        token_client.mint(&contract_id, &1_000_000_000_000);
        
        // Set ceiling
        client.set_budget_ceiling(&100_000_000_000);
        
        // Fund wave within ceiling
        let wave_escrow = Address::generate(&env);
        client.fund_wave(&wave_escrow, &50_000_000_000);
        
        // Verify
        assert_eq!(token_client.balance(&wave_escrow), 50_000_000_000);
    }

    #[test]
    #[should_panic(expected = "exceeds budget ceiling")]
    fn test_fund_wave_exceeds_ceiling() {
        let env = Env::default();
        env.mock_all_auths();

        let admin = Address::generate(&env);
        let token_id = env.register_stellar_asset_contract(admin.clone());
        let contract_id = env.register_contract(None, WaveTreasury);
        
        let client = WaveTreasuryClient::new(&env, &contract_id);
        let token_client = token::Client::new(&env, &token_id);

        client.initialize(&admin, &token_id);
        token_client.mint(&contract_id, &1_000_000_000_000);
        
        // Set ceiling to 100 tokens
        client.set_budget_ceiling(&100_000_000_000);
        
        // Try to fund with 200 tokens (should panic)
        let wave_escrow = Address::generate(&env);
        client.fund_wave(&wave_escrow, &200_000_000_000);
    }

    #[test]
    fn test_withdraw() {
        let env = Env::default();
        env.mock_all_auths();

        let admin = Address::generate(&env);
        let token_id = env.register_stellar_asset_contract(admin.clone());
        let contract_id = env.register_contract(None, WaveTreasury);
        
        let client = WaveTreasuryClient::new(&env, &contract_id);
        let token_client = token::Client::new(&env, &token_id);

        client.initialize(&admin, &token_id);
        token_client.mint(&contract_id, &1_000_000_000_000);
        
        // Withdraw to recovery address
        let recovery = Address::generate(&env);
        client.withdraw(&recovery, &500_000_000_000);
        
        assert_eq!(token_client.balance(&recovery), 500_000_000_000);
    }

    #[test]
    fn test_multiple_waves() {
        let env = Env::default();
        env.mock_all_auths();

        let admin = Address::generate(&env);
        let token_id = env.register_stellar_asset_contract(admin.clone());
        let contract_id = env.register_contract(None, WaveTreasury);
        
        let client = WaveTreasuryClient::new(&env, &contract_id);
        let token_client = token::Client::new(&env, &token_id);

        client.initialize(&admin, &token_id);
        token_client.mint(&contract_id, &1_000_000_000_000);
        client.set_budget_ceiling(&100_000_000_000);
        
        // Fund three different waves
        let wave1 = Address::generate(&env);
        let wave2 = Address::generate(&env);
        let wave3 = Address::generate(&env);
        
        client.fund_wave(&wave1, &50_000_000_000);
        client.fund_wave(&wave2, &75_000_000_000);
        client.fund_wave(&wave3, &100_000_000_000);
        
        assert_eq!(token_client.balance(&wave1), 50_000_000_000);
        assert_eq!(token_client.balance(&wave2), 75_000_000_000);
        assert_eq!(token_client.balance(&wave3), 100_000_000_000);
    }
}
```

### Running Tests

```bash
# Run all tests
cargo test

# Run tests with output
cargo test -- --nocapture

# Run a specific test
cargo test test_fund_wave_within_ceiling

# Run tests with Soroban SDK logging
RUST_LOG=soroban_sdk=debug cargo test
```

---

## Error Handling

The contract uses Rust's `panic!` and `assert!` for error handling. Common errors:

| Error | Cause | Solution |
|-------|-------|----------|
| `exceeds budget ceiling` | Funding amount > ceiling | Reduce amount or increase ceiling |
| `unwrap() on None` | Storage key not found | Ensure contract is initialized |
| `require_auth() failed` | Wrong signer | Sign with admin address |
| `insufficient balance` | Treasury has insufficient tokens | Fund the treasury first |

**Example error handling in client code:**

```rust
use soroban_sdk::InvokeError;

pub fn safe_fund_wave(
    env: &Env,
    treasury: &Address,
    wave_escrow: &Address,
    amount: i128
) -> Result<(), String> {
    let client = WaveTreasuryClient::new(env, treasury);
    
    match client.try_fund_wave(wave_escrow, &amount) {
        Ok(_) => Ok(()),
        Err(InvokeError::Contract(code)) => {
            Err(format!("Contract error: {}", code))
        },
        Err(e) => Err(format!("Invoke error: {:?}", e))
    }
}
```

---

## Monitoring and Events

### Adding Event Emission (Enhancement)

```rust
pub fn fund_wave(env: Env, wave_escrow: Address, amount: i128) {
    let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
    admin.require_auth();

    let budget_ceiling: i128 = env.storage().instance()
        .get(&Symbol::new(&env, "budget_ceiling"))
        .unwrap_or(i128::MAX);
    assert!(amount <= budget_ceiling, "exceeds budget ceiling");

    let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
    let client = token::Client::new(&env, &token);
    client.transfer(&env.current_contract_address(), &wave_escrow, &amount);
    
    // Emit event for monitoring
    env.events().publish(
        ("wave_funded",),
        (wave_escrow.clone(), amount)
    );
}
```

### Listening to Events

```bash
# Monitor treasury events in real-time
soroban events --start-ledger latest --id $CONTRACT_ID --network testnet
```

---

## Security Considerations

### 1. Admin Key Management

**❌ Bad Practice:**
```bash
# Never hardcode private keys
export ADMIN_SECRET="SXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX"
```

**✅ Good Practice:**
```bash
# Use Soroban's key management
soroban keys generate treasury-admin --network testnet

# Or use a hardware wallet / multisig
# In production, use a DAO contract as admin
```

---

### 2. Budget Ceiling Enforcement

```rust
// Always set a reasonable ceiling after initialization
treasury_client.initialize(&admin, &token);
treasury_client.set_budget_ceiling(&100_000_000_000); // 10,000 tokens

// Monitor ceiling usage
let remaining = ceiling - total_funded_this_wave;
if remaining < threshold {
    // Alert governance
}
```

---

### 3. Authorization Checks

Every mutating function requires admin auth:

```rust
admin.require_auth(); // This line prevents unauthorized access
```

**Attack scenario prevented:**
```
Attacker → fund_wave() → require_auth() → ❌ REJECTED (no admin signature)
```

---

### 4. Reentrancy Protection

Soroban's execution model prevents reentrancy attacks by design. However, always follow the checks-effects-interactions pattern:

```rust
pub fn fund_wave(env: Env, wave_escrow: Address, amount: i128) {
    // 1. CHECKS
    let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
    admin.require_auth();
    
    let budget_ceiling: i128 = env.storage().instance()
        .get(&Symbol::new(&env, "budget_ceiling"))
        .unwrap_or(i128::MAX);
    assert!(amount <= budget_ceiling, "exceeds budget ceiling");
    
    // 2. EFFECTS (none in this case, but would update state here)
    
    // 3. INTERACTIONS (external calls last)
    let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
    let client = token::Client::new(&env, &token);
    client.transfer(&env.current_contract_address(), &wave_escrow, &amount);
}
```

---

## Gas Optimization

### Storage Access Patterns

```rust
// ❌ Inefficient: Multiple storage reads
let admin1 = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
let admin2 = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();

// ✅ Efficient: Single storage read
let admin = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
// Reuse admin variable
```

### Symbol Caching

```rust
// Consider caching frequently used symbols
const ADMIN_KEY: Symbol = Symbol::short("admin");
const TOKEN_KEY: Symbol = Symbol::short("token");
const CEILING_KEY: Symbol = Symbol::short("ceiling");
```

---

## Upgradeability

Soroban contracts can be made upgradeable using the `deployer` pattern:

```rust
use soroban_sdk::contracterror;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum TreasuryError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    Unauthorized = 3,
    ExceedsCeiling = 4,
}

// Add version tracking
pub fn get_version(env: Env) -> u32 {
    env.storage().instance()
        .get(&Symbol::new(&env, "version"))
        .unwrap_or(1)
}

pub fn migrate(env: Env, new_version: u32) {
    let admin: Address = env.storage().instance()
        .get(&Symbol::new(&env, "admin"))
        .unwrap();
    admin.require_auth();
    
    env.storage().instance().set(&Symbol::new(&env, "version"), &new_version);
    // Perform migration logic here
}
```

---

## Future Enhancements

### 1. Time-Locked Withdrawals

```rust
#[contracttype]
pub struct PendingWithdrawal {
    pub to: Address,
    pub amount: i128,
    pub unlock_time: u64,
}

pub fn schedule_withdrawal(env: Env, to: Address, amount: i128, delay: u64) {
    let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
    admin.require_auth();
    
    let unlock_time = env.ledger().timestamp() + delay;
    let withdrawal = PendingWithdrawal { to, amount, unlock_time };
    
    env.storage().instance().set(&Symbol::new(&env, "pending"), &withdrawal);
}

pub fn execute_withdrawal(env: Env) {
    let withdrawal: PendingWithdrawal = env.storage().instance()
        .get(&Symbol::new(&env, "pending"))
        .unwrap();
    
    assert!(env.ledger().timestamp() >= withdrawal.unlock_time, "still locked");
    
    let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
    let client = token::Client::new(&env, &token);
    client.transfer(&env.current_contract_address(), &withdrawal.to, &withdrawal.amount);
    
    env.storage().instance().remove(&Symbol::new(&env, "pending"));
}
```

---

### 2. Yield Integration

```rust
pub fn deposit_to_yield_protocol(env: Env, protocol: Address, amount: i128) {
    let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
    admin.require_auth();
    
    let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
    let token_client = token::Client::new(&env, &token);
    
    // Approve protocol to spend tokens
    token_client.approve(&env.current_contract_address(), &protocol, &amount, &1000);
    
    // Call protocol's deposit function
    let protocol_client = YieldProtocolClient::new(&env, &protocol);
    protocol_client.deposit(&amount);
}
```

---

### 3. Multi-Token Support

```rust
use soroban_sdk::Map;

pub fn initialize_multi_token(env: Env, admin: Address, tokens: Map<Symbol, Address>) {
    admin.require_auth();
    env.storage().instance().set(&Symbol::new(&env, "admin"), &admin);
    env.storage().instance().set(&Symbol::new(&env, "tokens"), &tokens);
}

pub fn fund_wave_with_token(
    env: Env,
    token_symbol: Symbol,
    wave_escrow: Address,
    amount: i128
) {
    let admin: Address = env.storage().instance().get(&Symbol::new(&env, "admin")).unwrap();
    admin.require_auth();
    
    let tokens: Map<Symbol, Address> = env.storage().instance()
        .get(&Symbol::new(&env, "tokens"))
        .unwrap();
    
    let token = tokens.get(token_symbol).unwrap();
    let client = token::Client::new(&env, &token);
    client.transfer(&env.current_contract_address(), &wave_escrow, &amount);
}
```

---

### 4. On-Chain Governance Integration

```rust
pub fn propose_funding(
    env: Env,
    dao: Address,
    wave_escrow: Address,
    amount: i128
) -> u64 {
    let dao_client = DAOClient::new(&env, &dao);
    
    // Create proposal
    let proposal_id = dao_client.create_proposal(
        &Symbol::new(&env, "fund_wave"),
        &wave_escrow,
        &amount
    );
    
    proposal_id
}

pub fn execute_approved_funding(env: Env, dao: Address, proposal_id: u64) {
    let dao_client = DAOClient::new(&env, &dao);
    
    // Verify proposal passed
    assert!(dao_client.is_approved(&proposal_id), "proposal not approved");
    
    // Get proposal details and execute
    let (wave_escrow, amount) = dao_client.get_proposal_details(&proposal_id);
    
    let token: Address = env.storage().instance().get(&Symbol::new(&env, "token")).unwrap();
    let client = token::Client::new(&env, &token);
    client.transfer(&env.current_contract_address(), &wave_escrow, &amount);
}
```

---

## Resources

- [Soroban Documentation](https://soroban.stellar.org/docs)
- [SEP-41 Token Standard](https://github.com/stellar/stellar-protocol/blob/master/ecosystem/sep-0041.md)
- [Stellar Laboratory](https://laboratory.stellar.org/)
- [Soroban Examples](https://github.com/stellar/soroban-examples)
- [Stellar Discord](https://discord.gg/stellar)

---

## License

MIT License - see LICENSE file for details

---

## Contributing

Contributions are welcome! Please:

1. Fork the repository
2. Create a feature branch (`git checkout -b feature/amazing-feature`)
3. Commit your changes (`git commit -m 'Add amazing feature'`)
4. Push to the branch (`git push origin feature/amazing-feature`)
5. Open a Pull Request

---

## Support

For issues and questions:
- Open an issue on GitHub
- Join the Stellar Discord
- Check the Soroban documentation

---

**Built with ❤️ for the Stellar ecosystem**
