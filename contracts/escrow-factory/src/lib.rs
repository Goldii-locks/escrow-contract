//! Escrow factory contract for deterministic deployment of milestone escrows.
//!
//! Deploys one `milestone-escrow` contract per job deterministically from a
//! caller-supplied salt, with the platform admin configured as each escrow's
//! admin.

#![no_std]
// The soroban `contracttype`/`contracterror`/`contract` macros generate public
// `spec_xdr_*` functions that cannot carry docs, so `missing_docs` stays at
// `allow`; hand-written items are documented.
#![allow(missing_docs)]
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, xdr::ToXdr, Address, Bytes,
    BytesN, ContractExecutable, Env, Vec,
};

/// Factory error codes start at 1001 so a bare `Error(Contract, #)` identifies
/// the contract it came from (#1082). `milestone-escrow` keeps its codes below
/// 1000; without a separate range, code 1 meant "not initialised" from the factory and
/// "already initialised" from the escrow, and clients that map the number
/// without knowing which contract failed showed the opposite message.
pub const ERROR_CODE_BASE: u32 = 1000;

// The escrow's constructor ABI lives in one crate so it cannot drift here.
pub use escrow_types::{EscrowSettings, FundingMode};

/// Errors returned by the escrow factory contract.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// The factory has not been initialized yet; returned by all entry points
    /// and getters called before `initialize`.
    NotInitialized = 1001,
    /// `initialize` was called on an already-initialized factory.
    AlreadyInitialized = 1002,
    /// The caller is not the factory admin.
    Unauthorized = 1003,
    /// `create_escrow` was called with a token not on the factory's allow-list.
    TokenNotAllowed = 1004,
    /// `create_escrow` was called with a non-positive or invalid milestone amount.
    InvalidAmount = 1005,
    /// `create_escrow` was called with a dispute timeout outside
    /// `MIN_DISPUTE_TIMEOUT_SECONDS..=MAX_DISPUTE_TIMEOUT_SECONDS`.
    InvalidDisputeTimeout = 1006,
    /// The address passed to `allow_token` is not a token contract (#1084).
    InvalidToken = 1007,
    /// `escrow_at` was called with an index outside `0..escrow_count()` (#934).
    EscrowNotFound = 1008,
    /// `allow_token` would grow the allow-list past `MAX_ALLOWED_TOKENS` (#1085).
    TooManyTokens = 1009,
    /// An arithmetic operation overflowed (for example, `escrow_count`).
    ArithmeticOverflow = 1010,
    /// `activate_wasm_hash` or `cancel_wasm_hash` was called with no pending
    /// WASM hash proposal.
    NoPendingWasmHash = 1011,
    /// `propose_wasm_hash` or `set_wasm_hash` was called with an invalid WASM hash.
    InvalidWasmHash = 1012,
    /// `create_escrow` was called while the factory is paused.
    Paused = 1013,
}

/// Maximum number of tokens on the factory's allow-list (#1085), matching the
/// escrow's own `MAX_WHITELIST_SIZE`. The list lives in instance storage,
/// which is loaded on every call and has a ledger-entry size limit, so it must
/// stay bounded. A larger list would need one persistent key per token.
pub const MAX_ALLOWED_TOKENS: u32 = 50;

/// Mirrors `milestone_escrow::MIN_DISPUTE_TIMEOUT_SECONDS` (1 day).
pub const MIN_DISPUTE_TIMEOUT_SECONDS: u64 = 24 * 60 * 60;
/// Mirrors `milestone_escrow::MAX_DISPUTE_TIMEOUT_SECONDS` (180 days).
pub const MAX_DISPUTE_TIMEOUT_SECONDS: u64 = 180 * 24 * 60 * 60;
/// A proposed escrow WASM hash becomes active this long after it is proposed.
/// Seven days matches the escrow's treasury-update delay.
pub const WASM_HASH_DELAY: u64 = 7 * 24 * 60 * 60;

/// Number of most recent escrows kept per client in `client_escrows` (#934).
/// The registry by index is unbounded and authoritative; the per-client list
/// only saves a frontend from paging through it, so a small cap bounds the
/// per-creation write cost.
pub const MAX_CLIENT_ESCROWS: usize = 10;

/// Mirror of `milestone_escrow`'s TTL policy: extend a persistent entry once
/// it is within 30 days of expiring, out to one year.
const TTL_THRESHOLD: u32 = 30 * 24 * 60 * 5;
const TTL_EXTEND_TO: u32 = 365 * 24 * 60 * 5;

#[contracttype]
enum DataKey {
    Admin,
    WasmHash,
    AllowedTokens,
    /// Total number of escrows the factory has deployed.
    EscrowCount,
    /// Address of the escrow deployed at `index` (0-based, #934).
    EscrowByIndex(u64),
    /// Most recent `MAX_CLIENT_ESCROWS` escrows created by `Address`.
    ClientEscrows(Address),
    /// Most recent `MAX_CLIENT_ESCROWS` escrows where `Address` is the freelancer.
    FreelancerEscrows(Address),
    /// Most recent `MAX_CLIENT_ESCROWS` escrows where `Address` is the arbiter.
    ArbiterEscrows(Address),
    PendingWasmHash,
    Paused,
}

/// Payload of the factory's `tokallow` event. The token is in the data rather
/// than a topic so indexers decode it from the payload.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenAllowedEvent {
    /// Token that was added to the allowlist.
    pub token: Address,
}

/// A hash proposed by `propose_wasm_hash` and not yet active. Also returned by
/// the `get_pending_wasm_hash` view.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingWasmHash {
    /// Escrow WASM hash this record refers to.
    pub hash: BytesN<32>,
    /// Ledger timestamp from which the hash may be activated.
    pub effective_at: u64,
}

/// Payload of the factory's `whashprp` event.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WasmHashProposedEvent {
    /// Escrow WASM hash this record refers to.
    pub hash: BytesN<32>,
    /// Ledger timestamp from which the hash may be activated.
    pub effective_at: u64,
}

/// Payload of the factory's `whashcxl` event.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WasmHashCancelledEvent {
    /// Escrow WASM hash this record refers to.
    pub hash: BytesN<32>,
    /// Ledger timestamp from which the hash may be activated.
    pub effective_at: u64,
}

/// Payload of the factory's `whashact` event, published by the first
/// `create_escrow` at or after `effective_at`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WasmHashActivatedEvent {
    /// Escrow WASM hash this record refers to.
    pub hash: BytesN<32>,
    /// Ledger timestamp from which the hash may be activated.
    pub effective_at: u64,
}

/// Payload of the factory's `created` event. The party addresses are indexed
/// as topics (`created`, `client`, `freelancer`, `arbiter`) so RPC `getEvents`
/// can filter by participant; the data records everything needed to audit how
/// the escrow was configured, including the exact settings and escrow WASM hash
/// used for the deployment.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EscrowCreatedEvent {
    /// Address of the deployed escrow.
    pub escrow: Address,
    /// Zero-based registry index of this escrow; `escrow_at(index)` returns
    /// the address, and a gap between consecutive indexes means a creation
    /// reverted mid-transaction (#934).
    pub index: u64,
    /// Token the escrow is denominated in.
    pub token: Address,
    /// Sum of all milestone amounts, in the token's smallest unit.
    pub total_amount: i128,
    /// Number of milestones in the escrow.
    pub milestone_count: u32,
    /// Auto-release window in seconds.
    pub auto_release_seconds: u64,
    /// Settings the escrow was constructed with.
    pub settings: EscrowSettings,
    /// Escrow WASM hash the factory held when it deployed this escrow.
    pub wasm_hash: BytesN<32>,
}

/// The escrow factory contract.
#[contract]
pub struct EscrowFactory;

// Events keep the escrow's `publish` wire format (see milestone-escrow).
#[allow(deprecated)]
#[contractimpl]
impl EscrowFactory {
    /// Store the platform admin and the milestone-escrow wasm hash at deploy
    /// time, so no one can initialise a freshly deployed factory first (the
    /// escrow's own #665 fix, applied here).
    pub fn __constructor(env: Env, admin: Address, wasm_hash: BytesN<32>) {
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage().instance().set(&DataKey::WasmHash, &wasm_hash);
        env.storage()
            .instance()
            .set(&DataKey::AllowedTokens, &Vec::<Address>::new(&env));
        env.storage().instance().set(&DataKey::Paused, &false);
    }

    /// Allow a token to be used in escrows created by this factory.
    ///
    /// The address must belong to a token contract (issue #1084): a
    /// read-only `decimals()` call proves it before anything is stored, so a
    /// pasted G... account address or a contract id with one wrong character
    /// fails here with `InvalidToken` instead of when the first escrow funded
    /// with it breaks. The check runs only on this admin path, never in
    /// `create_escrow`, where it would tax every deployment.
    ///
    /// Re-allowing a listed token is a no-op. Adding a new token when the
    /// list already holds `MAX_ALLOWED_TOKENS` fails with `TooManyTokens`.
    pub fn allow_token(env: Env, admin: Address, token: Address) -> Result<(), Error> {
        Self::require_admin(&env, &admin)?;
        if soroban_sdk::token::Client::new(&env, &token)
            .try_decimals()
            .is_err()
        {
            return Err(Error::InvalidToken);
        }
        let mut tokens = Self::load_tokens(&env)?;
        if !tokens.contains(&token) {
            if tokens.len() >= MAX_ALLOWED_TOKENS {
                return Err(Error::TooManyTokens);
            }
            tokens.push_back(token.clone());
            env.storage()
                .instance()
                .set(&DataKey::AllowedTokens, &tokens);
            env.events()
                .publish((symbol_short!("tokallow"),), TokenAllowedEvent { token });
        }
        Ok(())
    }

    /// Remove a token from the factory's allowlist. Removing an absent token
    /// is a no-op. Existing escrows are unaffected: each escrow stores its own
    /// token, so only future `create_escrow` calls are restricted.
    pub fn disallow_token(env: Env, admin: Address, token: Address) -> Result<(), Error> {
        Self::require_admin(&env, &admin)?;
        let mut tokens = Self::load_tokens(&env)?;
        if let Some(index) = tokens.first_index_of(&token) {
            tokens.remove(index);
            env.storage()
                .instance()
                .set(&DataKey::AllowedTokens, &tokens);
        }
        env.events()
            .publish((symbol_short!("disallowd"), token), ());
        Ok(())
    }

    /// Stop new escrows from being deployed. Existing escrows are unaffected.
    /// Calling this while already paused is a no-op.
    pub fn pause(env: Env, admin: Address) -> Result<(), Error> {
        Self::require_admin(&env, &admin)?;
        if Self::paused(&env) {
            return Ok(());
        }
        env.storage().instance().set(&DataKey::Paused, &true);
        env.events().publish((symbol_short!("paused"),), ());
        Ok(())
    }

    /// Allow new escrows to be deployed again. Calling this while not paused
    /// is a no-op.
    pub fn unpause(env: Env, admin: Address) -> Result<(), Error> {
        Self::require_admin(&env, &admin)?;
        if !Self::paused(&env) {
            return Ok(());
        }
        env.storage().instance().set(&DataKey::Paused, &false);
        env.events().publish((symbol_short!("unpaused"),), ());
        Ok(())
    }

    /// Propose a new escrow WASM hash. It becomes active only after
    /// `WASM_HASH_DELAY`, giving clients time to react to an upgrade.
    ///
    /// `wasm` is the bytecode the hash refers to. Soroban SDK 28 has no view
    /// for checking whether a hash is already in the ledger, so uploading the
    /// bytes here and comparing the resulting hash is the only way to reject
    /// a typo before it can brick every later `create_escrow` call.
    pub fn propose_wasm_hash(
        env: Env,
        admin: Address,
        wasm_hash: BytesN<32>,
        wasm: Bytes,
    ) -> Result<(), Error> {
        Self::require_admin(&env, &admin)?;
        let uploaded: BytesN<32> = env.deployer().upload_contract_wasm(wasm);
        if uploaded != wasm_hash {
            return Err(Error::InvalidWasmHash);
        }
        let effective_at = env
            .ledger()
            .timestamp()
            .checked_add(WASM_HASH_DELAY)
            .ok_or(Error::ArithmeticOverflow)?;
        let pending = PendingWasmHash {
            hash: wasm_hash.clone(),
            effective_at,
        };
        env.storage()
            .instance()
            .set(&DataKey::PendingWasmHash, &pending);
        env.events().publish(
            (symbol_short!("whashprp"),),
            WasmHashProposedEvent {
                hash: wasm_hash,
                effective_at,
            },
        );
        Ok(())
    }

    /// Cancel a pending WASM hash proposal. The current hash remains active.
    pub fn cancel_wasm_hash_proposal(env: Env, admin: Address) -> Result<(), Error> {
        Self::require_admin(&env, &admin)?;
        let pending: PendingWasmHash = env
            .storage()
            .instance()
            .get(&DataKey::PendingWasmHash)
            .ok_or(Error::NoPendingWasmHash)?;
        env.storage().instance().remove(&DataKey::PendingWasmHash);
        env.events().publish(
            (symbol_short!("whashcxl"),),
            WasmHashCancelledEvent {
                hash: pending.hash,
                effective_at: pending.effective_at,
            },
        );
        Ok(())
    }

    /// The pending WASM hash proposal, if any. Returns
    /// `Error::NoPendingWasmHash` when no proposal is outstanding.
    pub fn get_pending_wasm_hash(env: Env) -> Result<PendingWasmHash, Error> {
        env.storage()
            .instance()
            .get(&DataKey::PendingWasmHash)
            .ok_or(Error::NoPendingWasmHash)
    }

    /// Deploy a new milestone-escrow contract.
    ///
    /// The platform admin becomes the escrow admin so the platform retains
    /// override capabilities regardless of who the client is.
    /// `salt` must be unique per job for a given client. The actual deployment
    /// salt is `sha256(client.to_xdr() || salt)`, so two clients reusing the
    /// same salt cannot front-run each other for the same escrow address.
    /// Frontends can predict the address with `escrow_address`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_escrow(
        env: Env,
        client: Address,
        freelancer: Address,
        arbiter: Address,
        token: Address,
        auto_release_seconds: u64,
        milestone_amounts: Vec<i128>,
        milestone_spec_hashes: Vec<BytesN<32>>,
        settings: EscrowSettings,
        salt: BytesN<32>,
    ) -> Result<Address, Error> {
        client.require_auth();

        if Self::paused(&env) {
            return Err(Error::Paused);
        }

        if milestone_amounts.is_empty() {
            return Err(Error::InvalidAmount);
        }
        if !(MIN_DISPUTE_TIMEOUT_SECONDS..=MAX_DISPUTE_TIMEOUT_SECONDS)
            .contains(&settings.dispute_timeout_seconds)
        {
            return Err(Error::InvalidDisputeTimeout);
        }

        // Summed up front for the `created` event; an overflowing total can
        // never be funded, so it is rejected like any other invalid amount.
        let milestone_count = milestone_amounts.len();
        let mut total_amount: i128 = 0;
        for amount in milestone_amounts.iter() {
            total_amount = total_amount
                .checked_add(amount)
                .ok_or(Error::InvalidAmount)?;
        }

        let tokens = Self::load_tokens(&env)?;
        if !tokens.contains(&token) {
            return Err(Error::TokenNotAllowed);
        }

        let admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotInitialized)?;

        let current_hash: BytesN<32> = env
            .storage()
            .instance()
            .get(&DataKey::WasmHash)
            .ok_or(Error::NotInitialized)?;

        // A proposal is used only after its timelock has elapsed. Applying it
        // here (rather than in a separate privileged call) means the stored
        // hash always matches the code used by the next deployment, and the
        // `created` event can report the exact hash that was deployed.
        let wasm_hash = if let Some(pending) = env
            .storage()
            .instance()
            .get::<_, PendingWasmHash>(&DataKey::PendingWasmHash)
        {
            if env.ledger().timestamp() >= pending.effective_at {
                env.storage()
                    .instance()
                    .set(&DataKey::WasmHash, &pending.hash);
                env.storage().instance().remove(&DataKey::PendingWasmHash);
                env.events().publish(
                    (symbol_short!("whashact"),),
                    WasmHashActivatedEvent {
                        hash: pending.hash.clone(),
                        effective_at: pending.effective_at,
                    },
                );
                pending.hash
            } else {
                current_hash
            }
        } else {
            current_hash
        };

        // Deploying runs the escrow's __constructor with these arguments, so
        // the escrow is initialised in the same call that creates it.
        let deploy_salt = Self::deploy_salt(&env, &client, &salt);
        let escrow: Address = env
            .deployer()
            .with_current_contract(deploy_salt)
            .deploy_contract(
                ContractExecutable::Wasm(wasm_hash.clone()),
                (
                    admin.clone(),
                    client.clone(),
                    freelancer.clone(),
                    arbiter.clone(),
                    token.clone(),
                    auto_release_seconds,
                    milestone_amounts,
                    milestone_spec_hashes,
                    settings,
                ),
            );

        // Instance data (admin, wasm hash, allowlist, count) lives in the
        // contract's instance entry, which has its own TTL.
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);

        // Registry (#934): one write per creation. The escrow is recorded at
        // the current index and the counter is bumped, so `escrow_count` /
        // `escrow_at` can list every escrow ever deployed without indexing
        // events. Persistent entries get explicit TTL extensions or they
        // would silently expire and hole the registry.
        let index: u64 = env
            .storage()
            .instance()
            .get(&DataKey::EscrowCount)
            .unwrap_or(0);
        let by_index = DataKey::EscrowByIndex(index);
        env.storage().persistent().set(&by_index, &escrow);
        env.storage()
            .persistent()
            .extend_ttl(&by_index, TTL_THRESHOLD, TTL_EXTEND_TO);
        env.storage()
            .instance()
            .set(&DataKey::EscrowCount, &(index + 1));

        let client_key = DataKey::ClientEscrows(client.clone());
        let mut recent: Vec<Address> = env
            .storage()
            .persistent()
            .get(&client_key)
            .unwrap_or_else(|| Vec::new(&env));
        if recent.len() as usize >= MAX_CLIENT_ESCROWS {
            recent.pop_front();
        }
        recent.push_back(escrow.clone());
        env.storage().persistent().set(&client_key, &recent);
        env.storage()
            .persistent()
            .extend_ttl(&client_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        let freelancer_key = DataKey::FreelancerEscrows(freelancer.clone());
        let mut recent_freelancer: Vec<Address> = env
            .storage()
            .persistent()
            .get(&freelancer_key)
            .unwrap_or_else(|| Vec::new(&env));
        if recent_freelancer.len() as usize >= MAX_CLIENT_ESCROWS {
            recent_freelancer.pop_front();
        }
        recent_freelancer.push_back(escrow.clone());
        env.storage()
            .persistent()
            .set(&freelancer_key, &recent_freelancer);
        env.storage()
            .persistent()
            .extend_ttl(&freelancer_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        let arbiter_key = DataKey::ArbiterEscrows(arbiter.clone());
        let mut recent_arbiter: Vec<Address> = env
            .storage()
            .persistent()
            .get(&arbiter_key)
            .unwrap_or_else(|| Vec::new(&env));
        if recent_arbiter.len() as usize >= MAX_CLIENT_ESCROWS {
            recent_arbiter.pop_front();
        }
        recent_arbiter.push_back(escrow.clone());
        env.storage()
            .persistent()
            .set(&arbiter_key, &recent_arbiter);
        env.storage()
            .persistent()
            .extend_ttl(&arbiter_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        env.events().publish(
            (symbol_short!("created"), client, freelancer, arbiter),
            EscrowCreatedEvent {
                escrow: escrow.clone(),
                index,
                token,
                total_amount,
                milestone_count,
                auto_release_seconds,
                settings,
                wasm_hash,
            },
        );

        Ok(escrow)
    }

    /// Predict the escrow address for a `(client, salt)` pair without
    /// deploying. Uses the same derivation as `create_escrow`.
    pub fn escrow_address(env: Env, client: Address, salt: BytesN<32>) -> Address {
        let deploy_salt = Self::deploy_salt(&env, &client, &salt);
        env.deployer()
            .with_current_contract(deploy_salt)
            .deployed_address()
    }

    /// Deployment salt: `sha256(client.to_xdr() || salt)`. Binding the client
    /// into the salt prevents an attacker from claiming a predictable address
    /// with their own `create_escrow` call before the intended client's call.
    fn deploy_salt(env: &Env, client: &Address, salt: &BytesN<32>) -> BytesN<32> {
        let mut preimage = client.clone().to_xdr(env);
        preimage.append(&salt.clone().to_xdr(env));
        env.crypto().sha256(&preimage).to_bytes()
    }

    /// Returns the factory's platform admin address.
    ///
    /// Returns [`Error::NotInitialized`] if the constructor has not run.
    pub fn get_admin(env: Env) -> Result<Address, Error> {
        env.storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotInitialized)
    }

    /// Returns the currently active `milestone-escrow` WASM hash.
    ///
    /// Returns [`Error::NotInitialized`] if the constructor has not run.
    pub fn get_wasm_hash(env: Env) -> Result<BytesN<32>, Error> {
        env.storage()
            .instance()
            .get(&DataKey::WasmHash)
            .ok_or(Error::NotInitialized)
    }

    /// Returns the list of token contracts currently allowed by the factory.
    ///
    /// Returns [`Error::NotInitialized`] if the constructor has not run.
    pub fn get_allowed_tokens(env: Env) -> Result<Vec<Address>, Error> {
        Self::load_tokens(&env)
    }

    /// Check whether a specific token is allowed by the factory.
    ///
    /// Returns `true` if the token is on the factory's allow-list, `false` otherwise.
    /// Returns `false` if the factory has not been initialized.
    ///
    /// This view reuses the same membership test that `create_escrow` performs
    /// internally, allowing callers (frontends or other contracts) to check
    /// token eligibility without fetching and scanning the entire allow-list.
    pub fn is_token_allowed(env: Env, token: Address) -> bool {
        match Self::load_tokens(&env) {
            Ok(tokens) => tokens.contains(&token),
            Err(_) => false,
        }
    }

    /// Total number of escrows the factory has deployed (#934). Indexes run
    /// `0..escrow_count()`, so a frontend can page the full registry even
    /// without an indexer or a backend.
    pub fn escrow_count(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::EscrowCount)
            .unwrap_or(0)
    }

    /// Address of the escrow deployed at `index` (0-based). Fails with
    /// `EscrowNotFound` for an index outside `0..escrow_count()`.
    pub fn escrow_at(env: Env, index: u64) -> Result<Address, Error> {
        env.storage()
            .persistent()
            .get(&DataKey::EscrowByIndex(index))
            .ok_or(Error::EscrowNotFound)
    }

    /// Most recent escrows created by `client`, newest last, capped at
    /// `MAX_CLIENT_ESCROWS`. The by-index registry is authoritative; this
    /// list saves a client's frontend from scanning it.
    pub fn client_escrows(env: Env, client: Address) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::ClientEscrows(client))
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Most recent escrows where `freelancer` is the freelancer, newest last,
    /// capped at `MAX_CLIENT_ESCROWS`. Allows a freelancer to list their jobs
    /// without scanning the full registry. Note that clients choose the
    /// freelancer address, so a client can spam a freelancer's list up to the
    /// cap (pushing out older entries).
    pub fn freelancer_escrows(env: Env, freelancer: Address) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::FreelancerEscrows(freelancer))
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Most recent escrows where `arbiter` is the arbiter, newest last, capped
    /// at `MAX_CLIENT_ESCROWS`. Allows an arbiter to list their disputes
    /// without scanning the full registry. Note that clients choose the
    /// arbiter address, so a client can spam an arbiter's list up to the
    /// cap (pushing out older entries).
    pub fn arbiter_escrows(env: Env, arbiter: Address) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::ArbiterEscrows(arbiter))
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Whether new escrow deployments are currently blocked.
    pub fn is_paused(env: Env) -> bool {
        Self::paused(&env)
    }

    fn paused(env: &Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
    }

    fn require_admin(env: &Env, admin: &Address) -> Result<(), Error> {
        admin.require_auth();
        let stored: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotInitialized)?;
        if stored != *admin {
            return Err(Error::Unauthorized);
        }
        Ok(())
    }

    fn load_tokens(env: &Env) -> Result<Vec<Address>, Error> {
        env.storage()
            .instance()
            .get(&DataKey::AllowedTokens)
            .ok_or(Error::NotInitialized)
    }
}

#[cfg(test)]
mod test;

#[cfg(test)]
mod event_docs_sync;

#[cfg(test)]
mod error_docs_sync;
