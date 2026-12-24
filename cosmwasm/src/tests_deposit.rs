//! Tests for the commitment deposit (spam protection), typed errors in `RewardPr` and the
//! `pr_reward` event attributes.

use cosmwasm_std::{
    coin, coins,
    testing::{message_info, mock_dependencies, mock_env, MockApi, MockQuerier, MockStorage},
    to_json_string, Addr, BankMsg, Binary, Coin, CosmosMsg, Env, OwnedDeps, Response,
};

use crate::{
    contract::{execute, instantiate},
    error::Error,
    models::{
        github::GITHUB_USER_URL,
        reclaim::{ClaimInfo, CompleteClaimData, Proof, SignedClaim, JSON_BODY_RULE, USER_ID_RULE},
    },
    msg::{
        CommitAccountMsg, CommitRepoMsg, ExecuteMsg, InstantiateMsg, LinkAccountMsg, LinkRepoMsg,
        RewardPrMsg,
    },
    state::{LabelConfig, Repo, RepoConfig, USER_COMMITMENTS},
    utils::sha256,
};

type Deps = OwnedDeps<MockStorage, MockApi, MockQuerier>;

const GITHUB_USER_ID: u64 = 42;
const SECRET: &[u8] = b"super secret value";
const DENOM: &str = "stake";
const DEPOSIT: u128 = 1_000;

fn setup() -> (Deps, Env) {
    let mut deps = mock_dependencies();
    let env = mock_env();
    let msg = InstantiateMsg {
        verifier_address: deps.api.addr_make("verifier"),
        commitment_delay_min_height: 1,
        commitment_delay_max_height: 100,
        commitment_deposit: Some(coin(DEPOSIT, DENOM)),
        treasury: Some(deps.api.addr_make("treasury")),
    };
    let creator = deps.api.addr_make("creator");
    instantiate(deps.as_mut(), env.clone(), message_info(&creator, &[]), msg).unwrap();
    (deps, env)
}

fn after_blocks(env: &Env, blocks: u64) -> Env {
    let mut env = env.clone();
    env.block.height += blocks;
    env
}

fn exec_as(
    deps: &mut Deps,
    env: &Env,
    sender: &str,
    funds: &[Coin],
    msg: ExecuteMsg,
) -> Result<Response, Error> {
    let sender = deps.api.addr_make(sender);
    execute(
        deps.as_mut(),
        env.clone(),
        message_info(&sender, funds),
        msg,
    )
}

fn parameters(url: &str) -> String {
    let rule = if url == GITHUB_USER_URL {
        USER_ID_RULE
    } else {
        JSON_BODY_RULE
    };
    let rule = to_json_string(rule).unwrap();
    format!(
        r#"{{"body":"","method":"GET","responseMatches":[{{"type":"regex","value":{rule}}}],"responseRedactions":[],"url":"{url}"}}"#
    )
}

fn proof(context: &str, url: &str) -> Proof {
    Proof {
        claim_info: ClaimInfo {
            provider: "http".to_owned(),
            parameters: parameters(url),
            context: context.to_owned(),
        },
        signed_claim: SignedClaim {
            claim: CompleteClaimData {
                identifier: "0x01".to_owned(),
                owner: "0x02".to_owned(),
                epoch: 1,
                timestamp_s: 1,
            },
            signatures: vec![format!("0x{}", url.len())],
        },
    }
}

fn user_proof() -> Proof {
    proof(
        &format!(r#"{{"extractedParameters":{{"id":"{GITHUB_USER_ID}"}}}}"#),
        "https://api.github.com/user",
    )
}

fn pr_proof(org: &str, repo: &str, number: u64, label_id: u64) -> Proof {
    let body = format!(
        r#"{{\"url\":\"https://api.github.com/repos/{org}/{repo}/pulls/{number}\",\"number\":{number},\"user\":{{\"id\":{GITHUB_USER_ID}}},\"merged\":true,\"labels\":[{{\"id\":{label_id}}}]}}"#
    );
    proof(
        &format!(r#"{{"extractedParameters":{{"json":"{body}"}}}}"#),
        &format!("https://api.github.com/repos/{org}/{repo}/pulls/{number}"),
    )
}

fn commit_account_msg(deps: &Deps, recipient: &str) -> ExecuteMsg {
    ExecuteMsg::CommitAccount(CommitAccountMsg {
        commitment_key: Binary::from(sha256(SECRET)),
        github_user_id: GITHUB_USER_ID,
        recipient_address: deps.api.addr_make(recipient),
    })
}

fn bank_sends(res: &Response) -> Vec<(String, Vec<Coin>)> {
    res.messages
        .iter()
        .filter_map(|m| match &m.msg {
            CosmosMsg::Bank(BankMsg::Send { to_address, amount }) => {
                Some((to_address.clone(), amount.clone()))
            }
            _ => None,
        })
        .collect()
}

fn link_account(deps: &mut Deps, env: &Env, recipient: &str) -> Result<Response, Error> {
    let recipient_address = deps.api.addr_make(recipient);
    exec_as(
        deps,
        &after_blocks(env, 5),
        recipient,
        &[],
        ExecuteMsg::LinkAccount(LinkAccountMsg {
            recipient_address,
            proof: user_proof(),
            secret: SECRET.into(),
        }),
    )
}

#[test]
fn commit_without_deposit_is_rejected() {
    let (mut deps, env) = setup();
    let msg = commit_account_msg(&deps, "alice");
    let err = exec_as(&mut deps, &env, "alice", &[], msg).unwrap_err();
    assert_eq!(err, Error::InsufficientDeposit(coin(DEPOSIT, DENOM)));
}

#[test]
fn commit_with_too_small_deposit_is_rejected() {
    let (mut deps, env) = setup();
    let msg = commit_account_msg(&deps, "alice");
    let err = exec_as(&mut deps, &env, "alice", &coins(DEPOSIT - 1, DENOM), msg).unwrap_err();
    assert_eq!(err, Error::InsufficientDeposit(coin(DEPOSIT, DENOM)));
}

#[test]
fn commit_stores_committer_and_deposit() {
    let (mut deps, env) = setup();
    let msg = commit_account_msg(&deps, "alice");
    exec_as(&mut deps, &env, "alice", &coins(DEPOSIT, DENOM), msg).unwrap();

    let commitment = USER_COMMITMENTS
        .load(&deps.storage, GITHUB_USER_ID)
        .unwrap();
    assert_eq!(commitment.committer, deps.api.addr_make("alice"));
    assert_eq!(commitment.deposit, coins(DEPOSIT, DENOM));
}

#[test]
fn successful_link_refunds_the_deposit_to_the_committer() {
    let (mut deps, env) = setup();
    let msg = commit_account_msg(&deps, "alice");
    exec_as(&mut deps, &env, "alice", &coins(DEPOSIT, DENOM), msg).unwrap();

    let res = link_account(&mut deps, &env, "alice").unwrap();

    assert_eq!(
        bank_sends(&res),
        vec![(
            deps.api.addr_make("alice").to_string(),
            coins(DEPOSIT, DENOM)
        )]
    );
}

#[test]
fn overwriting_an_expired_commitment_forfeits_its_deposit_to_the_treasury() {
    let (mut deps, env) = setup();
    let spam = commit_account_msg(&deps, "mallory");
    exec_as(&mut deps, &env, "mallory", &coins(DEPOSIT, DENOM), spam).unwrap();

    let later = after_blocks(&env, 100);
    let msg = commit_account_msg(&deps, "alice");
    let res = exec_as(&mut deps, &later, "alice", &coins(DEPOSIT, DENOM), msg).unwrap();

    assert_eq!(
        bank_sends(&res),
        vec![(
            deps.api.addr_make("treasury").to_string(),
            coins(DEPOSIT, DENOM)
        )]
    );
    let commitment = USER_COMMITMENTS
        .load(&deps.storage, GITHUB_USER_ID)
        .unwrap();
    assert_eq!(commitment.committer, deps.api.addr_make("alice"));
}

#[test]
fn active_commitment_cannot_be_overwritten() {
    let (mut deps, env) = setup();
    let first = commit_account_msg(&deps, "alice");
    exec_as(&mut deps, &env, "alice", &coins(DEPOSIT, DENOM), first).unwrap();

    let second = commit_account_msg(&deps, "mallory");
    let err = exec_as(
        &mut deps,
        &after_blocks(&env, 10),
        "mallory",
        &coins(DEPOSIT, DENOM),
        second,
    )
    .unwrap_err();
    assert!(matches!(err, Error::CommitmentAlreadyExists(_)));
}

#[test]
fn deposit_is_optional_when_not_configured() {
    let mut deps = mock_dependencies();
    let env = mock_env();
    let msg = InstantiateMsg {
        verifier_address: deps.api.addr_make("verifier"),
        commitment_delay_min_height: 1,
        commitment_delay_max_height: 100,
        commitment_deposit: None,
        treasury: None,
    };
    let creator = deps.api.addr_make("creator");
    instantiate(deps.as_mut(), env.clone(), message_info(&creator, &[]), msg).unwrap();

    let msg = commit_account_msg(&deps, "alice");
    exec_as(&mut deps, &env, "alice", &[], msg).unwrap();
    let res = link_account(&mut deps, &env, "alice").unwrap();
    assert!(bank_sends(&res).is_empty());
}

fn register_repo(deps: &mut Deps, env: &Env, org: &str, repo: &str, label_id: u64) {
    let config = RepoConfig {
        label_configs: vec![LabelConfig {
            label_id,
            reward_contract: deps.api.addr_make("reward"),
            reward_config: "100".to_owned(),
        }],
    };
    let commit = ExecuteMsg::CommitRepo(CommitRepoMsg {
        commitment_key: Binary::from(sha256(SECRET)),
        repo: Repo::from((org, repo)),
        config: config.clone(),
    });
    exec_as(deps, env, "admin", &coins(DEPOSIT, DENOM), commit).unwrap();
    let link = ExecuteMsg::LinkRepo(LinkRepoMsg {
        repo: Repo::from((org, repo)),
        config,
        secret: SECRET.into(),
        repo_admin_permissions_proof: proof(
            r#"{"extractedParameters":{"json":"{\"permissions\":{\"admin\":true}}"}}"#,
            &format!("https://api.github.com/repos/{org}/{repo}"),
        ),
    });
    let res = exec_as(deps, &after_blocks(env, 5), "admin", &[], link).unwrap();
    assert_eq!(
        bank_sends(&res),
        vec![(
            deps.api.addr_make("admin").to_string(),
            coins(DEPOSIT, DENOM)
        )]
    );
}

fn linked_user(deps: &mut Deps, env: &Env) {
    let msg = commit_account_msg(deps, "alice");
    exec_as(deps, env, "alice", &coins(DEPOSIT, DENOM), msg).unwrap();
    link_account(deps, env, "alice").unwrap();
}

#[test]
fn reward_for_unregistered_repo_returns_typed_error() {
    let (mut deps, env) = setup();
    linked_user(&mut deps, &env);

    let err = exec_as(
        &mut deps,
        &env,
        "anyone",
        &[],
        ExecuteMsg::RewardPr(RewardPrMsg {
            proof: pr_proof("org", "unknown", 7, 1),
        }),
    )
    .unwrap_err();
    assert_eq!(
        err,
        Error::RepoNotRegistered(Repo::from(("org", "unknown")))
    );
}

#[test]
fn reward_with_mismatched_pr_number_returns_typed_error() {
    let (mut deps, env) = setup();
    linked_user(&mut deps, &env);
    register_repo(&mut deps, &env, "org", "repo", 1);

    let mut proof = pr_proof("org", "repo", 7, 1);
    proof.claim_info.parameters = parameters("https://api.github.com/repos/org/repo/pulls/8");
    let err = exec_as(
        &mut deps,
        &env,
        "anyone",
        &[],
        ExecuteMsg::RewardPr(RewardPrMsg { proof }),
    )
    .unwrap_err();
    assert_eq!(err, Error::InvalidPrUrl);
}

#[test]
fn pr_reward_event_has_distinct_user_and_recipient_attributes() {
    let (mut deps, env) = setup();
    linked_user(&mut deps, &env);
    register_repo(&mut deps, &env, "org", "repo", 1);

    let res = exec_as(
        &mut deps,
        &env,
        "anyone",
        &[],
        ExecuteMsg::RewardPr(RewardPrMsg {
            proof: pr_proof("org", "repo", 7, 1),
        }),
    )
    .unwrap();

    let event = res.events.iter().find(|e| e.ty == "pr_reward").unwrap();
    let get = |key: &str| {
        event
            .attributes
            .iter()
            .filter(|a| a.key == key)
            .map(|a| a.value.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(get("user"), vec![GITHUB_USER_ID.to_string()]);
    assert_eq!(
        get("recipient"),
        vec![Addr::unchecked(deps.api.addr_make("alice")).to_string()]
    );
}
