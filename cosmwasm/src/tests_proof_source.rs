//! The attestor signs a claim about *any* URL and *any* extraction rule the prover picks, so the
//! contract must check that a proof was made for the expected GitHub endpoint with the expected
//! rule. Otherwise a valid proof about something else can be used to impersonate a GitHub user.

use cosmwasm_std::{
    testing::{message_info, mock_dependencies, mock_env, MockApi, MockQuerier, MockStorage},
    Env, OwnedDeps, Response,
};

use crate::{
    contract::{execute, instantiate},
    error::Error,
    models::reclaim::{ClaimInfo, CompleteClaimData, Proof, SignedClaim},
    msg::{
        CommitAccountMsg, CommitRepoMsg, ExecuteMsg, InstantiateMsg, LinkAccountMsg, LinkRepoMsg,
        RewardPrMsg,
    },
    state::{LabelConfig, Repo, RepoConfig, USERS},
    utils::sha256,
};

type Deps = OwnedDeps<MockStorage, MockApi, MockQuerier>;

const VICTIM_ID: u64 = 583_231;
const SECRET: &[u8] = b"super secret value";
const ID_RULE: &str = r#"\"id\"\\s*:\\s*(?<id>\\d+)"#;
const JSON_RULE: &str = r"(?<json>\\{.+\\})";

fn setup() -> (Deps, Env) {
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
    (deps, env)
}

/// `parameters` as signed by the attestor, `rule` being the JSON-escaped extraction regex.
fn parameters(method: &str, url: &str, rule: &str, redactions: &str) -> String {
    format!(
        r#"{{"body":"","headers":{{"Accept":"application/vnd.github+json"}},"method":"{method}","responseMatches":[{{"type":"regex","value":"{rule}"}}],"responseRedactions":{redactions},"url":"{url}"}}"#
    )
}

fn proof(context: &str, parameters: String) -> Proof {
    Proof {
        claim_info: ClaimInfo {
            provider: "http".to_owned(),
            parameters,
            context: context.to_owned(),
        },
        signed_claim: SignedClaim {
            claim: CompleteClaimData {
                identifier: "0x01".to_owned(),
                owner: "0x02".to_owned(),
                epoch: 1,
                timestamp_s: 1,
            },
            signatures: vec!["0x03".to_owned()],
        },
    }
}

fn exec(deps: &mut Deps, env: &Env, blocks: u64, msg: ExecuteMsg) -> Result<Response, Error> {
    let mut env = env.clone();
    env.block.height += blocks;
    let sender = deps.api.addr_make("mallory");
    execute(deps.as_mut(), env, message_info(&sender, &[]), msg)
}

/// Commits to the victim's GitHub id and reveals it with the given proof parameters.
fn link_victim(parameters: String) -> (Deps, Result<Response, Error>) {
    let (mut deps, env) = setup();
    let mallory = deps.api.addr_make("mallory");
    exec(
        &mut deps,
        &env,
        0,
        ExecuteMsg::CommitAccount(CommitAccountMsg {
            commitment_key: sha256(SECRET).into(),
            github_user_id: VICTIM_ID,
            recipient_address: mallory.clone(),
        }),
    )
    .unwrap();
    let context = format!(r#"{{"extractedParameters":{{"id":"{VICTIM_ID}"}}}}"#);
    let res = exec(
        &mut deps,
        &env,
        5,
        ExecuteMsg::LinkAccount(LinkAccountMsg {
            recipient_address: mallory,
            proof: proof(&context, parameters),
            secret: SECRET.into(),
        }),
    );
    (deps, res)
}

#[test]
fn link_account_accepts_the_authenticated_user_endpoint() {
    let url = "https://api.github.com/user";
    let (deps, res) = link_victim(parameters("GET", url, ID_RULE, "[]"));
    res.unwrap();
    assert!(USERS.has(&deps.storage, VICTIM_ID));
}

/// Finding B-14: `/users/{login}` is public and also contains the user id.
#[test]
fn link_account_rejects_proof_of_public_profile() {
    let url = "https://api.github.com/users/victim";
    let (deps, res) = link_victim(parameters("GET", url, ID_RULE, "[]"));
    assert_eq!(res.unwrap_err(), Error::UnexpectedProofRequest);
    assert!(!USERS.has(&deps.storage, VICTIM_ID));
}

/// Finding B-14: the prover controls every byte returned by their own server.
#[test]
fn link_account_rejects_proof_from_another_host() {
    let url = "https://attacker.example/user";
    let (_, res) = link_victim(parameters("GET", url, ID_RULE, "[]"));
    assert_eq!(res.unwrap_err(), Error::UnexpectedProofRequest);
}

/// Finding B-14: the attacker's own `/user` response, reading the "id" from their bio.
#[test]
fn link_account_rejects_another_extraction_rule() {
    let url = "https://api.github.com/user";
    let rule = r#"\"bio\":\"(?<id>\\d+)\""#;
    let (_, res) = link_victim(parameters("GET", url, rule, "[]"));
    assert_eq!(res.unwrap_err(), Error::UnexpectedProofRequest);
}

#[test]
fn link_account_rejects_another_method_and_redactions() {
    let url = "https://api.github.com/user";
    let (_, res) = link_victim(parameters("POST", url, ID_RULE, "[]"));
    assert_eq!(res.unwrap_err(), Error::UnexpectedProofRequest);

    let redactions = r#"[{"jsonPath":"$.bio"}]"#;
    let (_, res) = link_victim(parameters("GET", url, ID_RULE, redactions));
    assert_eq!(res.unwrap_err(), Error::UnexpectedProofRequest);
}

#[test]
fn link_repo_rejects_another_extraction_rule() {
    let (mut deps, env) = setup();
    let config = RepoConfig {
        label_configs: vec![LabelConfig {
            label_id: 1,
            reward_contract: deps.api.addr_make("reward"),
            reward_config: "100".to_owned(),
        }],
    };
    let commit = ExecuteMsg::CommitRepo(CommitRepoMsg {
        commitment_key: sha256(SECRET).into(),
        repo: Repo::from(("org", "repo")),
        config: config.clone(),
    });
    exec(&mut deps, &env, 0, commit).unwrap();

    let link = |rule: &str| {
        ExecuteMsg::LinkRepo(LinkRepoMsg {
            repo: Repo::from(("org", "repo")),
            config: config.clone(),
            secret: SECRET.into(),
            repo_admin_permissions_proof: proof(
                r#"{"extractedParameters":{"json":"{\"permissions\":{\"admin\":true}}"}}"#,
                parameters("GET", "https://api.github.com/repos/org/repo", rule, "[]"),
            ),
        })
    };
    let err = exec(&mut deps, &env, 5, link(r"x(?<json>\\{.+\\})")).unwrap_err();
    assert_eq!(err, Error::UnexpectedProofRequest);
    exec(&mut deps, &env, 5, link(JSON_RULE)).unwrap();
}

#[test]
fn reward_pr_rejects_another_extraction_rule() {
    let (mut deps, env) = setup();
    let url = "https://api.github.com/repos/org/repo/pulls/7";
    let context = r#"{"extractedParameters":{"json":"{\"url\":\"u\",\"number\":7,\"user\":{\"id\":1},\"merged\":true,\"labels\":[]}"}}"#;
    let msg = ExecuteMsg::RewardPr(RewardPrMsg {
        proof: proof(context, parameters("GET", url, r"x(?<json>\\{.+\\})", "[]")),
    });
    let err = exec(&mut deps, &env, 0, msg).unwrap_err();
    assert_eq!(err, Error::UnexpectedProofRequest);
}
