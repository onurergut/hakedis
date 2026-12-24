//! Scenarios running Hakediş, the token and NFT reward contracts and cw20-base together on a
//! simulated chain. Only the Reclaim verifier and cw721-base are replaced by mocks.

use cosmwasm_std::{
    coin, coins, to_json_binary, Addr, Binary, Deps, DepsMut, Empty, Env, Event, MessageInfo,
    Response, StdError, StdResult, Uint128,
};
use cw_multi_test::{App, AppResponse, Contract, ContractWrapper, Executor};
use hakedis::{
    error::Error,
    models::{
        github::GITHUB_USER_URL,
        reclaim::{ClaimInfo, CompleteClaimData, Proof, SignedClaim, JSON_BODY_RULE, USER_ID_RULE},
        reward::PrReward,
    },
    msg::{
        CommitAccountMsg, CommitRepoMsg, ExecuteMsg, InstantiateMsg, LinkAccountMsg, LinkRepoMsg,
        PrEligibility, QueryMsg, QueryRewardsResponse, RewardExecuteMsg, RewardMsg, RewardPrMsg,
        VerifierMsg,
    },
    state::{Commitment, Config, LabelConfig, Repo, RepoConfig},
    utils::sha256,
};
use hakedis_nft_reward::msg as nft;
use hakedis_token_reward::msg as token;

const DENOM: &str = "stake";
const DEPOSIT: u128 = 1_000;
const MIN_DELAY: u64 = 2;
const MAX_DELAY: u64 = 100;
const ALICE_ID: u64 = 42;
const SECRET: &[u8] = b"super secret value";
const FORGED: &str = "0xforged";

// ---- mocks -------------------------------------------------------------------------------------

fn no_init(_: DepsMut, _: Env, _: MessageInfo, _: Binary) -> StdResult<Response> {
    Ok(Response::new())
}

fn no_query(_: Deps, _: Env, _: Empty) -> StdResult<Binary> {
    to_json_binary(&Empty {})
}

/// Accepts every proof except the ones signed with [`FORGED`].
fn verifier() -> Box<dyn Contract<Empty>> {
    fn execute(_: DepsMut, _: Env, _: MessageInfo, msg: VerifierMsg) -> StdResult<Response> {
        let VerifierMsg::VerifyProof(msg) = msg;
        if msg.proof.signed_claim.signatures == [FORGED] {
            return Err(StdError::generic_err("invalid signature"));
        }
        Ok(Response::new())
    }
    Box::new(ContractWrapper::new(
        execute,
        |_: DepsMut, _: Env, _: MessageInfo, _: Empty| -> StdResult<Response> {
            Ok(Response::new())
        },
        no_query,
    ))
}

/// Records the minted NFTs as events.
fn cw721() -> Box<dyn Contract<Empty>> {
    fn execute(
        _: DepsMut,
        _: Env,
        _: MessageInfo,
        msg: nft::cw721::ExecuteMsg,
    ) -> StdResult<Response> {
        let nft::cw721::ExecuteMsg::Mint {
            token_id, owner, ..
        } = msg;
        Ok(Response::new().add_event(
            Event::new("mint")
                .add_attribute("token_id", token_id)
                .add_attribute("owner", owner),
        ))
    }
    fn instantiate(
        d: DepsMut,
        e: Env,
        i: MessageInfo,
        _: nft::cw721::InstantiateMsg,
    ) -> StdResult<Response> {
        no_init(d, e, i, Binary::default())
    }
    Box::new(ContractWrapper::new(execute, instantiate, no_query))
}

// ---- proofs ------------------------------------------------------------------------------------

fn proof(context: String, url: &str, rule: &str, signature: &str) -> Proof {
    let rule = cosmwasm_std::to_json_string(rule).unwrap();
    Proof {
        claim_info: ClaimInfo {
            provider: "http".to_owned(),
            parameters: format!(
                r#"{{"body":"","method":"GET","responseMatches":[{{"type":"regex","value":{rule}}}],"responseRedactions":[],"url":"{url}"}}"#
            ),
            context,
        },
        signed_claim: SignedClaim {
            claim: CompleteClaimData {
                identifier: "0x01".to_owned(),
                owner: "0x02".to_owned(),
                epoch: 1,
                timestamp_s: 1,
            },
            signatures: vec![signature.to_owned()],
        },
    }
}

fn user_proof(id: &str) -> Proof {
    let context = format!(r#"{{"extractedParameters":{{"id":"{id}"}}}}"#);
    proof(context, GITHUB_USER_URL, USER_ID_RULE, "0x03")
}

fn json_proof(url: &str, json: &str) -> Proof {
    let json = cosmwasm_std::to_json_string(json).unwrap();
    let context = format!(r#"{{"extractedParameters":{{"json":{json}}}}}"#);
    proof(context, url, JSON_BODY_RULE, "0x03")
}

fn admin_proof(repo: &str, admin: bool) -> Proof {
    json_proof(
        &format!("https://api.github.com/repos/org/{repo}"),
        &format!(r#"{{"permissions":{{"admin":{admin}}}}}"#),
    )
}

fn pr_proof(repo: &str, number: u64, merged: bool, labels: &[u64]) -> Proof {
    let url = format!("https://api.github.com/repos/org/{repo}/pulls/{number}");
    let labels: Vec<_> = labels
        .iter()
        .map(|id| format!(r#"{{"id":{id}}}"#))
        .collect();
    let json = format!(
        r#"{{"url":"{url}","number":{number},"user":{{"id":{ALICE_ID}}},"merged":{merged},"labels":[{}]}}"#,
        labels.join(",")
    );
    json_proof(&url, &json)
}

// ---- environment -------------------------------------------------------------------------------

struct Chain {
    app: App,
    hakedis: Addr,
    token_code: u64,
    cw20_code: u64,
    nft_code: u64,
    cw721_code: u64,
}

fn setup() -> Chain {
    let mut app = App::default();
    for name in ["alice", "mallory", "admin"] {
        let to = app.api().addr_make(name);
        app.init_modules(|router, _, storage| {
            router
                .bank
                .init_balance(storage, &to, coins(10_000, DENOM))
                .unwrap();
        });
    }
    let owner = app.api().addr_make("owner");
    let verifier_code = app.store_code(verifier());
    let verifier_address = app
        .instantiate_contract(
            verifier_code,
            owner.clone(),
            &Empty {},
            &[],
            "verifier",
            None,
        )
        .unwrap();
    let hakedis_code = app.store_code(Box::new(
        ContractWrapper::new(
            hakedis::contract::execute,
            hakedis::contract::instantiate,
            hakedis::contract::query,
        )
        .with_migrate(hakedis::contract::migrate),
    ));
    let treasury = app.api().addr_make("treasury");
    let hakedis = app
        .instantiate_contract(
            hakedis_code,
            owner.clone(),
            &InstantiateMsg {
                verifier_address,
                commitment_delay_min_height: MIN_DELAY,
                commitment_delay_max_height: MAX_DELAY,
                commitment_deposit: Some(coin(DEPOSIT, DENOM)),
                treasury: Some(treasury),
            },
            &[],
            "hakedis",
            Some(owner.to_string()),
        )
        .unwrap();
    let cw20_code = app.store_code(Box::new(ContractWrapper::new(
        cw20_base::contract::execute,
        cw20_base::contract::instantiate,
        cw20_base::contract::query,
    )));
    let token_code = app.store_code(Box::new(
        ContractWrapper::new(
            hakedis_token_reward::contract::execute,
            hakedis_token_reward::contract::instantiate,
            hakedis_token_reward::contract::query,
        )
        .with_migrate(hakedis_token_reward::contract::migrate),
    ));
    let nft_code = app.store_code(Box::new(
        ContractWrapper::new(
            hakedis_nft_reward::contract::execute,
            hakedis_nft_reward::contract::instantiate,
            hakedis_nft_reward::contract::query,
        )
        .with_migrate(hakedis_nft_reward::contract::migrate),
    ));
    let cw721_code = app.store_code(cw721());
    Chain {
        app,
        hakedis,
        token_code,
        cw20_code,
        nft_code,
        cw721_code,
    }
}

type Res<T> = Result<T, Error>;

impl Chain {
    fn addr(&self, name: &str) -> Addr {
        self.app.api().addr_make(name)
    }

    fn balance(&self, name: &str) -> u128 {
        self.app
            .wrap()
            .query_balance(self.addr(name), DENOM)
            .unwrap()
            .amount
            .u128()
    }

    fn blocks(&mut self, n: u64) {
        self.app.update_block(|block| block.height += n);
    }

    /// Contract errors are downcast to [`Error`]; errors of other contracts panic.
    fn exec(&mut self, sender: &str, funds: u128, msg: ExecuteMsg) -> Res<AppResponse> {
        let sender = self.addr(sender);
        let funds = if funds == 0 {
            vec![]
        } else {
            coins(funds, DENOM)
        };
        self.app
            .execute_contract(sender, self.hakedis.clone(), &msg, &funds)
            .map_err(|e| e.downcast::<Error>().unwrap())
    }

    fn query<T: serde_shim::De>(&self, msg: &QueryMsg) -> T {
        self.app
            .wrap()
            .query_wasm_smart(&self.hakedis, msg)
            .unwrap()
    }

    fn commit_account(&mut self, name: &str, secret: &[u8]) -> Res<AppResponse> {
        let recipient_address = self.addr(name);
        self.exec(
            name,
            DEPOSIT,
            ExecuteMsg::CommitAccount(CommitAccountMsg {
                commitment_key: sha256(secret).into(),
                github_user_id: ALICE_ID,
                recipient_address,
            }),
        )
    }

    fn link_account(&mut self, name: &str, secret: &[u8], proof: Proof) -> Res<AppResponse> {
        let recipient_address = self.addr(name);
        self.exec(
            name,
            0,
            ExecuteMsg::LinkAccount(LinkAccountMsg {
                recipient_address,
                proof,
                secret: secret.into(),
            }),
        )
    }

    fn linked_alice(&mut self) {
        self.commit_account("alice", SECRET).unwrap();
        self.blocks(5);
        self.link_account("alice", SECRET, user_proof("42"))
            .unwrap();
    }

    fn token_reward(&mut self, valid_repos: Vec<Repo>, valid_orgs: Vec<String>) -> Addr {
        let msg = token::InstantiateMsg {
            hakedis_address: self.hakedis.clone(),
            config: token::Config {
                name: "Hakedis Token".to_owned(),
                symbol: "HAK".to_owned(),
                decimals: 0,
                valid_repos,
                valid_orgs,
                cw20_base_code_id: self.cw20_code,
            },
        };
        let admin = self.addr("admin");
        let code = self.token_code;
        self.app
            .instantiate_contract(code, admin, &msg, &[], "token", None)
            .unwrap()
    }

    fn nft_reward(&mut self) -> Addr {
        let msg = nft::InstantiateMsg {
            hakedis_address: self.hakedis.clone(),
            config: nft::Config {
                collection_name: "Contributor Badge".to_owned(),
                symbol: "BADGE".to_owned(),
                valid_repos: vec![],
                valid_orgs: vec!["org".to_owned()],
                cw721_base_code_id: self.cw721_code,
            },
        };
        let admin = self.addr("admin");
        let code = self.nft_code;
        self.app
            .instantiate_contract(code, admin, &msg, &[], "nft", None)
            .unwrap()
    }

    fn commit_repo(&mut self, repo: &str, config: &RepoConfig) -> Res<AppResponse> {
        self.exec(
            "admin",
            DEPOSIT,
            ExecuteMsg::CommitRepo(CommitRepoMsg {
                commitment_key: sha256(SECRET).into(),
                repo: Repo::from(("org", repo)),
                config: config.clone(),
            }),
        )
    }

    fn link_repo(&mut self, repo: &str, config: &RepoConfig, proof: Proof) -> Res<AppResponse> {
        self.exec(
            "admin",
            0,
            ExecuteMsg::LinkRepo(LinkRepoMsg {
                repo: Repo::from(("org", repo)),
                config: config.clone(),
                secret: SECRET.into(),
                repo_admin_permissions_proof: proof,
            }),
        )
    }

    fn register_repo(&mut self, repo: &str, rewards: &[(u64, &Addr, &str)]) -> RepoConfig {
        let config = RepoConfig {
            label_configs: rewards
                .iter()
                .map(|(label_id, contract, reward_config)| LabelConfig {
                    label_id: *label_id,
                    reward_contract: (*contract).clone(),
                    reward_config: (*reward_config).to_owned(),
                })
                .collect(),
        };
        self.commit_repo(repo, &config).unwrap();
        self.blocks(5);
        self.link_repo(repo, &config, admin_proof(repo, true))
            .unwrap();
        config
    }

    fn reward(&mut self, proof: Proof) -> Res<AppResponse> {
        self.exec("mallory", 0, ExecuteMsg::RewardPr(RewardPrMsg { proof }))
    }

    fn eligibility(&self, repo: &str, pr_id: u64) -> PrEligibility {
        self.query(&QueryMsg::QueryPrEligibility {
            repo: Repo::from(("org", repo)),
            pr_id,
            github_user_id: ALICE_ID,
        })
    }

    fn rewards_of(&self, contract: &Addr, repo: &str, pr_id: u64) -> QueryRewardsResponse {
        // the query messages of the token and NFT contracts are identical
        let msg = token::QueryMsg::Rewards(RewardMsg {
            repo: Repo::from(("org", repo)),
            pr_id,
            user_id: ALICE_ID,
            recipient_address: self.addr("alice"),
            reward_config: "100".to_owned(),
        });
        self.app.wrap().query_wasm_smart(contract, &msg).unwrap()
    }

    /// Address of the cw20 token minted by a token reward contract.
    fn token_of(&self, reward: &Addr) -> String {
        match self.rewards_of(reward, "unclaimed", 0).rewards.remove(0) {
            PrReward::Token { denom, .. } => denom,
            other => panic!("unexpected reward {other:?}"),
        }
    }

    fn tokens(&self, token: &str, name: &str) -> Uint128 {
        let msg = cw20::Cw20QueryMsg::Balance {
            address: self.addr(name).to_string(),
        };
        let res: cw20::BalanceResponse = self.app.wrap().query_wasm_smart(token, &msg).unwrap();
        res.balance
    }
}

mod serde_shim {
    /// `DeserializeOwned` without a direct dependency on serde.
    pub trait De: cosmwasm_schema::serde::de::DeserializeOwned {}
    impl<T: cosmwasm_schema::serde::de::DeserializeOwned> De for T {}
}

// ---- account linking ---------------------------------------------------------------------------

/// TC-01
#[test]
fn account_is_linked_and_deposit_refunded() {
    let mut env = setup();
    let query = QueryMsg::UserCommitment {
        github_user_id: ALICE_ID,
    };

    env.commit_account("alice", SECRET).unwrap();
    assert_eq!(env.balance("alice"), 10_000 - DEPOSIT);
    let commitment: Option<Commitment<Addr>> = env.query(&query);
    assert_eq!(commitment.unwrap().value, env.addr("alice"));

    env.blocks(5);
    env.link_account("alice", SECRET, user_proof("42")).unwrap();

    assert_eq!(env.balance("alice"), 10_000);
    let linked: Option<Addr> = env.query(&QueryMsg::LinkedAddress {
        github_user_id: ALICE_ID,
    });
    assert_eq!(linked, Some(env.addr("alice")));
    let commitment: Option<Commitment<Addr>> = env.query(&query);
    assert_eq!(commitment, None);
}

/// TC-02
#[test]
fn wrong_secret_is_rejected() {
    let mut env = setup();
    env.commit_account("alice", SECRET).unwrap();
    env.blocks(5);
    let err = env
        .link_account("alice", b"wrong", user_proof("42"))
        .unwrap_err();
    assert_eq!(err, Error::InvalidCommitmentKey);
}

/// TC-03: the reveal is valid in `[MIN_DELAY, MAX_DELAY)` blocks after the commitment.
#[test]
fn reveal_is_only_accepted_inside_the_window() {
    for (delay, valid) in [
        (0, false),
        (MIN_DELAY - 1, false),
        (MIN_DELAY, true),
        (MAX_DELAY - 1, true),
        (MAX_DELAY, false),
        (MAX_DELAY + 50, false),
    ] {
        let mut env = setup();
        env.commit_account("alice", SECRET).unwrap();
        env.blocks(delay);
        let res = env.link_account("alice", SECRET, user_proof("42"));
        if valid {
            res.unwrap();
        } else {
            assert_eq!(res.unwrap_err(), Error::CommitmentExpired, "delay {delay}");
        }
    }
}

/// TC-04
#[test]
fn proof_cannot_be_reused() {
    let mut env = setup();
    env.linked_alice();
    env.commit_account("mallory", b"other").unwrap();
    env.blocks(5);
    let err = env
        .link_account("mallory", b"other", user_proof("42"))
        .unwrap_err();
    assert_eq!(err, Error::ProofAlreadySubmitted);
}

#[test]
fn malformed_account_messages_are_rejected() {
    let mut env = setup();
    let err = env
        .link_account("alice", SECRET, user_proof("42"))
        .unwrap_err();
    assert_eq!(err, Error::UserCommitmentNotFound(ALICE_ID));

    let err = env
        .link_account("alice", SECRET, user_proof("not a number"))
        .unwrap_err();
    assert_eq!(err, Error::InvalidUserId);

    let mut broken = user_proof("42");
    broken.claim_info.context = "{".to_owned();
    let err = env.link_account("alice", SECRET, broken).unwrap_err();
    assert!(matches!(err, Error::InvalidContext(_)));

    let recipient_address = env.addr("alice");
    let short_key = ExecuteMsg::CommitAccount(CommitAccountMsg {
        commitment_key: Binary::from(b"short"),
        github_user_id: ALICE_ID,
        recipient_address,
    });
    let err = env.exec("alice", DEPOSIT, short_key).unwrap_err();
    assert_eq!(err, Error::InvalidCommitmentLength(5));
}

/// TC-11: mallory blocks alice's id; the deposit is forfeited once the commitment expires.
#[test]
fn spam_commitment_costs_the_spammer_the_deposit() {
    let mut env = setup();
    env.commit_account("mallory", b"spam").unwrap();
    env.blocks(MAX_DELAY - 1);
    assert!(matches!(
        env.commit_account("alice", SECRET).unwrap_err(),
        Error::CommitmentAlreadyExists(_)
    ));
    env.blocks(1);
    env.commit_account("alice", SECRET).unwrap();
    assert_eq!(env.balance("mallory"), 10_000 - DEPOSIT);
    assert_eq!(env.balance("treasury"), DEPOSIT);
}

// ---- repo registration -------------------------------------------------------------------------

#[test]
fn repo_is_registered_with_the_committed_config() {
    let mut env = setup();
    let reward = env.token_reward(vec![Repo::from(("org", "repo"))], vec![]);
    let config = env.register_repo("repo", &[(1, &reward, "100")]);

    let repo = Repo::from(("org", "repo"));
    let stored: Option<RepoConfig> = env.query(&QueryMsg::RepoConfig { repo: repo.clone() });
    assert_eq!(stored, Some(config));
    let repos: Vec<Repo> = env.query(&QueryMsg::Repos {});
    assert_eq!(repos, vec![repo.clone()]);
    let commitment: Option<Commitment<RepoConfig>> = env.query(&QueryMsg::RepoCommitment { repo });
    assert_eq!(commitment, None);
    assert_eq!(env.balance("admin"), 10_000);
    let config: Config = env.query(&QueryMsg::Config {});
    assert_eq!(config.commitment_deposit, Some(coin(DEPOSIT, DENOM)));
}

#[test]
fn invalid_repo_registrations_are_rejected() {
    let mut env = setup();
    let reward = env.token_reward(vec![], vec!["org".to_owned()]);
    let config = |amount: &str| RepoConfig {
        label_configs: vec![LabelConfig {
            label_id: 1,
            reward_contract: reward.clone(),
            reward_config: amount.to_owned(),
        }],
    };

    let err = env
        .link_repo("repo", &config("100"), admin_proof("repo", true))
        .unwrap_err();
    assert_eq!(
        err,
        Error::RepoCommitmentNotFound(Repo::from(("org", "repo")))
    );

    env.commit_repo("repo", &config("100")).unwrap();
    let err = env
        .link_repo("repo", &config("100"), admin_proof("repo", true))
        .unwrap_err();
    assert_eq!(err, Error::CommitmentExpired);

    env.blocks(5);
    let err = env
        .link_repo("repo", &config("100"), admin_proof("repo", false))
        .unwrap_err();
    assert_eq!(err, Error::InsufficientPermissions);

    let err = env
        .link_repo("repo", &config("999"), admin_proof("repo", true))
        .unwrap_err();
    assert_eq!(err, Error::InvalidCommitment);

    let not_a_repo = json_proof(
        "https://api.github.com/user",
        r#"{"permissions":{"admin":true}}"#,
    );
    let err = env
        .link_repo("repo", &config("100"), not_a_repo)
        .unwrap_err();
    assert_eq!(err, Error::InvalidCollaboratorUrl);

    let not_json = json_proof("https://api.github.com/repos/org/repo", "{}");
    let err = env.link_repo("repo", &config("100"), not_json).unwrap_err();
    assert!(matches!(err, Error::InvalidExtractedParameters(_)));
}

// ---- rewards -----------------------------------------------------------------------------------

/// TC-07
#[test]
fn unmerged_pr_is_not_rewarded() {
    let mut env = setup();
    env.linked_alice();
    let reward = env.token_reward(vec![], vec!["org".to_owned()]);
    env.register_repo("repo", &[(1, &reward, "100")]);

    let err = env.reward(pr_proof("repo", 7, false, &[1])).unwrap_err();
    assert_eq!(err, Error::PrNotMerged);
    assert_eq!(env.eligibility("repo", 7), PrEligibility::Eligible);
}

/// TC-08
#[test]
fn pr_is_rewarded_once() {
    let mut env = setup();
    env.linked_alice();
    let reward = env.token_reward(vec![Repo::from(("org", "repo"))], vec![]);
    env.register_repo("repo", &[(1, &reward, "100")]);
    let token = env.token_of(&reward);

    env.reward(pr_proof("repo", 7, true, &[1])).unwrap();
    // a proof with a different body for the same pull request
    let err = env.reward(pr_proof("repo", 7, true, &[1, 2])).unwrap_err();
    assert_eq!(err, Error::PrAlreadyRewarded(7));

    assert_eq!(env.tokens(&token, "alice"), Uint128::new(100));
    assert_eq!(env.tokens(&token, "mallory"), Uint128::zero());
    assert_eq!(env.eligibility("repo", 7), PrEligibility::Claimed);
    assert!(env.rewards_of(&reward, "repo", 7).claimed);

    env.reward(pr_proof("repo", 8, true, &[1])).unwrap();
    assert_eq!(env.tokens(&token, "alice"), Uint128::new(200));
}

/// TC-09: two labels with three rewards, one of them an NFT; the third label is not configured.
#[test]
fn all_rewards_of_all_labels_are_paid() {
    let mut env = setup();
    env.linked_alice();
    let first = env.token_reward(vec![], vec!["org".to_owned()]);
    let second = env.token_reward(vec![Repo::from(("org", "repo"))], vec![]);
    let badge = env.nft_reward();
    env.register_repo(
        "repo",
        &[(1, &first, "100"), (1, &badge, ""), (2, &second, "50")],
    );

    let res = env.reward(pr_proof("repo", 7, true, &[1, 2, 3])).unwrap();

    assert_eq!(
        env.tokens(&env.token_of(&first), "alice"),
        Uint128::new(100)
    );
    assert_eq!(
        env.tokens(&env.token_of(&second), "alice"),
        Uint128::new(50)
    );
    let owner = env.addr("alice").to_string();
    res.assert_event(
        &Event::new("wasm-mint")
            .add_attribute("token_id", "1")
            .add_attribute("owner", owner),
    );
    assert_eq!(
        res.events.iter().filter(|e| e.ty == "wasm-reward").count(),
        3
    );
    let claimed = env.rewards_of(&badge, "repo", 7);
    assert!(claimed.claimed);
    let next = env.rewards_of(&badge, "repo", 8);
    assert!(!next.claimed);
}

/// TC-10: a proof rejected by the verifier leaves no trace.
#[test]
fn forged_proof_reverts_all_changes() {
    let mut env = setup();
    env.linked_alice();
    let reward = env.token_reward(vec![], vec!["org".to_owned()]);
    env.register_repo("repo", &[(1, &reward, "100")]);
    let token = env.token_of(&reward);

    let mut forged = pr_proof("repo", 7, true, &[1]);
    forged.signed_claim.signatures = vec![FORGED.to_owned()];
    let sender = env.addr("mallory");
    let msg = ExecuteMsg::RewardPr(RewardPrMsg { proof: forged });
    let hakedis = env.hakedis.clone();
    let err = env
        .app
        .execute_contract(sender, hakedis, &msg, &[])
        .unwrap_err();
    assert!(err.root_cause().to_string().contains("invalid signature"));

    assert_eq!(env.tokens(&token, "alice"), Uint128::zero());
    assert_eq!(env.eligibility("repo", 7), PrEligibility::Eligible);
    env.reward(pr_proof("repo", 7, true, &[1])).unwrap();
}

#[test]
fn rewards_need_a_linked_user_and_a_registered_repo() {
    let mut env = setup();
    assert_eq!(env.eligibility("repo", 7), PrEligibility::Ineligible);
    let err = env.reward(pr_proof("repo", 7, true, &[1])).unwrap_err();
    assert_eq!(err, Error::UserNotFound(ALICE_ID));

    env.linked_alice();
    assert_eq!(env.eligibility("repo", 7), PrEligibility::Ineligible);
    let err = env.reward(pr_proof("repo", 7, true, &[1])).unwrap_err();
    assert_eq!(err, Error::RepoNotRegistered(Repo::from(("org", "repo"))));
}

/// Finding B-15: anyone can submit the proof of a merged PR. If its label has not been added yet,
/// marking the PR as rewarded would burn the contributor's reward.
#[test]
fn pr_without_a_rewarded_label_stays_claimable() {
    let mut env = setup();
    env.linked_alice();
    let reward = env.token_reward(vec![], vec!["org".to_owned()]);
    env.register_repo("repo", &[(1, &reward, "100")]);

    let err = env.reward(pr_proof("repo", 7, true, &[9])).unwrap_err();
    assert_eq!(err, Error::NoRewards(7));
    assert_eq!(env.eligibility("repo", 7), PrEligibility::Eligible);
    env.reward(pr_proof("repo", 7, true, &[1])).unwrap();
}

// ---- reward contracts --------------------------------------------------------------------------

#[test]
fn reward_contracts_only_accept_hakedis_and_allowed_repos() {
    let mut env = setup();
    env.linked_alice();
    let allowed = vec![Repo::from(("org", "other"))];
    let token_reward = env.token_reward(allowed, vec![]);
    let badge = env.nft_reward();

    let recipient_address = env.addr("mallory");
    let msg = RewardExecuteMsg::Reward(RewardMsg {
        repo: Repo::from(("org", "other")),
        pr_id: 1,
        user_id: 1,
        recipient_address: recipient_address.clone(),
        reward_config: "1000000".to_owned(),
    });
    for contract in [&token_reward, &badge] {
        let err = env
            .app
            .execute_contract(recipient_address.clone(), contract.clone(), &msg, &[])
            .unwrap_err();
        assert_eq!(err.root_cause().to_string(), "only hakedis");
    }

    // registered on Hakediş, but not allowed by the token contract
    env.register_repo("repo", &[(1, &token_reward, "100")]);
    let hakedis = env.hakedis.clone();
    let claim = ExecuteMsg::RewardPr(RewardPrMsg {
        proof: pr_proof("repo", 7, true, &[1]),
    });
    let err = env
        .app
        .execute_contract(recipient_address.clone(), hakedis.clone(), &claim, &[])
        .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "repo org/repo not allowed");

    // a reward amount that is not a number
    env.register_repo("other", &[(1, &token_reward, "many")]);
    let claim = ExecuteMsg::RewardPr(RewardPrMsg {
        proof: pr_proof("other", 7, true, &[1]),
    });
    let err = env
        .app
        .execute_contract(recipient_address, hakedis, &claim, &[])
        .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "invalid config");
    assert_eq!(env.eligibility("other", 7), PrEligibility::Eligible);
}
