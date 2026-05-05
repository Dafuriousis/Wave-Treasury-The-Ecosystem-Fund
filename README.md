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

```bash
# Build
soroban contract build

# Deploy
soroban contract deploy \
  --wasm target/wasm32-unknown-unknown/release/wave_treasury.wasm \
  --source <DEPLOYER_SECRET_KEY> \
  --network testnet

# Initialize
soroban contract invoke \
  --id <CONTRACT_ID> \
  --source <ADMIN_SECRET_KEY> \
  -- initialize \
  --admin <ADMIN_ADDRESS> \
  --token <TOKEN_CONTRACT_ADDRESS>
```

---

## Future Enhancements

- **Time-locked withdrawals** — require a delay between scheduling and executing a withdrawal, preventing sudden treasury drains
- **Yield integration** — idle treasury funds deposited into DeFi protocols (e.g., liquidity pools) to grow the bounty pool between waves
- **Multi-token support** — allow the treasury to hold and distribute multiple token types
- **On-chain governance hooks** — replace the single admin with a proposal/vote system for `fund_wave` approvals
