use cosmwasm_std::{
    ensure, to_json_binary, to_json_string, wasm_execute, Addr, BankMsg, Binary, Coin, Deps,
    DepsMut, Env, Event, MessageInfo, Response, StdResult, SubMsg, Uint128, WasmMsg,
};
use cw_storage_plus::{Map, PrimaryKey};
use serde::{de::DeserializeOwned, Serialize};

use crate::{
    error::Error,
    event,
    models::{
        github::{PrBody, UserRepoBody, GITHUB_USER_URL},
        reclaim::{
            JsonExtractedParameters, Proof, UserExtractedParameters, JSON_BODY_RULE, USER_ID_RULE,
        },
    },
    msg::{
        ExecuteMsg, InstantiateMsg, LinkAccountMsg, LinkRepoMsg, MigrateMsg, PrEligibility,
        QueryMsg, RewardExecuteMsg, RewardMsg, RewardPrMsg, VerifierMsg, VerifyProofMsg,
    },
    state::{
        Commitment, Config, Repo, CONFIG, EXISTING_PROOFS, REPOS, REPO_COMMITMENTS, REWARDED_PRS,
        USERS, USER_COMMITMENTS,
    },
    utils::{parse_github_api_pull_request_url, parse_github_api_repos_url, sha256},
};

pub const SERIALIZATION_INFALLIBLE_MSG: &str = "serialization is infallible";
pub const STORAGE_ACCESS_INFALLIBLE_MSG: &str = "storage access is infallible";

#[cfg_attr(not(feature = "library"), cosmwasm_std::entry_point)]
#[allow(clippy::needless_pass_by_value)]
pub fn instantiate(
    deps: DepsMut,
    _env: Env,
    _info: MessageInfo,
    msg: InstantiateMsg,
) -> StdResult<Response> {
    assert!(msg.commitment_delay_min_height < msg.commitment_delay_max_height);

    let state = Config {
        // repo: msg.repo,
        verifier_address: msg.verifier_address,
        commitment_delay_min_height: msg.commitment_delay_min_height,
        commitment_delay_max_height: msg.commitment_delay_max_height,
        commitment_deposit: msg.commitment_deposit,
        treasury: msg.treasury,
    };

    CONFIG.save(deps.storage, &state)?;

    Ok(Response::default())
}

#[cfg_attr(not(feature = "library"), cosmwasm_std::entry_point)]
#[allow(clippy::needless_pass_by_value)]
pub fn query(deps: Deps, _env: Env, msg: QueryMsg) -> StdResult<Binary> {
    match msg {
        QueryMsg::Config {} => Ok(to_json_binary(&CONFIG.load(deps.storage)?)?),
        QueryMsg::LinkedAddress { github_user_id } => Ok(to_json_binary(
            &USERS.may_load(deps.storage, github_user_id)?,
        )?),
        QueryMsg::UserCommitment { github_user_id } => Ok(to_json_binary(
            &USER_COMMITMENTS.may_load(deps.storage, github_user_id)?,
        )?),
        QueryMsg::RepoCommitment { repo } => Ok(to_json_binary(
            &REPO_COMMITMENTS.may_load(deps.storage, repo)?,
        )?),
        QueryMsg::Repos {} => Ok(to_json_binary(
            &REPOS
                .range(deps.storage, None, None, cosmwasm_std::Order::Ascending)
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .map(|((org, repo), _)| Repo { org, repo })
                .collect::<Vec<_>>(),
        )?),
        QueryMsg::RepoConfig { repo } => Ok(to_json_binary(
            &REPOS.may_load(deps.storage, (repo.org, repo.repo))?,
        )?),
        QueryMsg::QueryPrEligibility {
            repo,
            pr_id,
            github_user_id,
        } => {
            let eligibility = if !USERS.has(deps.storage, github_user_id) {
                // if the user has not yet linked, the pr is not eligible
                PrEligibility::Ineligible
            } else if REPOS.has(deps.storage, (repo.org.clone(), repo.repo.clone())) {
                if REWARDED_PRS.has(deps.storage, (repo.org, repo.repo, pr_id)) {
                    PrEligibility::Claimed
                } else {
                    PrEligibility::Eligible
                }
            } else {
                // if the repo has not been linked, the pr is not eligible
                PrEligibility::Ineligible
            };

            Ok(to_json_binary(&eligibility)?)
        }
    }
}

#[cfg_attr(not(feature = "library"), cosmwasm_std::entry_point)]
#[allow(clippy::needless_pass_by_value)]
pub fn migrate(_: DepsMut, _: Env, _: MigrateMsg) -> StdResult<Response> {
    Ok(Response::default())
}

#[cfg_attr(not(feature = "library"), cosmwasm_std::entry_point)]
#[allow(clippy::needless_pass_by_value)]
pub fn execute(
    mut deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, Error> {
    let config = CONFIG.load(deps.storage).expect("config must exist");

    match msg {
        ExecuteMsg::CommitRepo(msg) => commit(
            &mut deps,
            &env,
            &info,
            msg.repo,
            msg.config,
            msg.commitment_key,
            &REPO_COMMITMENTS,
            &config,
        ),
        ExecuteMsg::LinkRepo(msg) => link_repo(&mut deps, &env, msg, &config),

        ExecuteMsg::CommitAccount(msg) => commit(
            &mut deps,
            &env,
            &info,
            msg.github_user_id,
            msg.recipient_address,
            msg.commitment_key,
            &USER_COMMITMENTS,
            &config,
        ),
        ExecuteMsg::LinkAccount(msg) => link_account(&mut deps, &env, msg, &config),

        ExecuteMsg::RewardPr(msg) => reward_pr(&mut deps, msg, &config),
        // ExecuteMsg::AdminResetAll => {
        //     USERS.clear(deps.storage);
        //     EXISTING_PROOFS.clear(deps.storage);
        //     USER_COMMITMENTS.clear(deps.storage);
        //     REPO_COMMITMENTS.clear(deps.storage);
        //     REPOS.clear(deps.storage);
        //     REWARDED_PRS.clear(deps.storage);

        //     Ok(Response::default())
        // }
    }
}

#[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
fn commit<'a, Key: PrimaryKey<'a>, Value: Clone + Serialize + DeserializeOwned>(
    deps: &mut DepsMut,
    env: &Env,
    info: &MessageInfo,
    key: Key,
    value: Value,
    commitment_key: Binary,
    store: &Map<Key, Commitment<Value>>,
    config: &Config,
) -> Result<Response, Error> {
    let mut response = Response::new();

    if let Some(commitment) = store
        .may_load(deps.storage, key.clone())
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG)
    {
        if env.block.height - commitment.commitment_height >= config.commitment_delay_max_height {
            // expired: the old commitment is overwritten and its deposit is forfeited
            if let (Some(treasury), false) = (&config.treasury, commitment.deposit.is_empty()) {
                response = response.add_message(BankMsg::Send {
                    to_address: treasury.to_string(),
                    amount: commitment.deposit,
                });
            }
        } else {
            return Err(Error::CommitmentAlreadyExists(commitment_key));
        }
    }

    ensure!(
        commitment_key.len() == 32,
        Error::InvalidCommitmentLength(commitment_key.len())
    );

    let deposit = match &config.commitment_deposit {
        Some(required) => {
            let sent = info
                .funds
                .iter()
                .find(|c| c.denom == required.denom)
                .map_or(Uint128::zero(), |c| c.amount);
            ensure!(
                sent >= required.amount,
                Error::InsufficientDeposit(required.clone())
            );
            vec![Coin::new(sent, required.denom.clone())]
        }
        None => vec![],
    };

    store
        .save(
            deps.storage,
            key,
            &Commitment {
                commitment_key,
                commitment_height: env.block.height,
                committer: info.sender.clone(),
                deposit,
                value: value.clone(),
            },
        )
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG);

    Ok(response.add_event(Event::new("commit").add_attribute(
        std::str::from_utf8(store.namespace_bytes()).expect("valid utf8; qed;"),
        to_json_string(&value).expect(SERIALIZATION_INFALLIBLE_MSG),
    )))
}

/// Refunds the deposit of a revealed commitment to its committer.
fn refund_deposit<T>(commitment: &Commitment<T>) -> Option<BankMsg> {
    (!commitment.deposit.is_empty()).then(|| BankMsg::Send {
        to_address: commitment.committer.to_string(),
        amount: commitment.deposit.clone(),
    })
}

fn link_repo(
    deps: &mut DepsMut,
    env: &Env,
    msg: LinkRepoMsg,
    config: &Config,
) -> Result<Response, Error> {
    ensure_new_proof(deps, &msg.repo_admin_permissions_proof)?;

    let admin_permissions_body = msg
        .repo_admin_permissions_proof
        .deserialize_context::<JsonExtractedParameters>()?
        .extracted_parameters
        .deserialize_json::<UserRepoBody>()?;

    ensure!(
        admin_permissions_body.permissions.admin,
        Error::InsufficientPermissions
    );

    let parameters = msg
        .repo_admin_permissions_proof
        .expect_rule(JSON_BODY_RULE)?;
    let (org, repo) =
        parse_github_api_repos_url(&parameters.url).ok_or(Error::InvalidCollaboratorUrl)?;

    // the admin permissions proof is only valid for the repo it was generated for
    ensure!(
        msg.repo.org == org && msg.repo.repo == repo,
        Error::InvalidRepo
    );

    let commitment_key = sha256(msg.secret.as_slice());

    let commitment = REPO_COMMITMENTS
        .may_load(
            deps.storage,
            Repo {
                org: org.to_owned(),
                repo: repo.to_owned(),
            },
        )
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG)
        .ok_or(Error::RepoCommitmentNotFound(msg.repo.clone()))?;

    ensure!(
        (config.commitment_delay_min_height..config.commitment_delay_max_height)
            .contains(&(env.block.height - commitment.commitment_height)),
        Error::CommitmentExpired
    );

    // ensure that the originally committed repo and config are the same as the values provided in
    // the link message
    ensure!(
        commitment_key == commitment.commitment_key && commitment.value == msg.config,
        Error::InvalidCommitment
    );

    // remove commitment now that the repo has been linked
    REPO_COMMITMENTS.remove(
        deps.storage,
        Repo {
            org: org.to_owned(),
            repo: repo.to_owned(),
        },
    );

    REPOS
        .save(deps.storage, (msg.repo.org, msg.repo.repo), &msg.config)
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG);

    Ok(Response::new()
        .add_messages(refund_deposit(&commitment))
        .add_submessages([verify_proof_sub_msg(
            &config.verifier_address,
            msg.repo_admin_permissions_proof,
        )])
        .add_event(Event::new("link_repo").add_attribute("repo", format!("{org}/{repo}"))))
}

fn link_account(
    deps: &mut DepsMut,
    env: &Env,
    msg: LinkAccountMsg,
    config: &Config,
) -> Result<Response, Error> {
    ensure_new_proof(deps, &msg.proof)?;

    ensure!(
        msg.proof.expect_rule(USER_ID_RULE)?.url == GITHUB_USER_URL,
        Error::UnexpectedProofRequest
    );

    let context = msg.proof.deserialize_context::<UserExtractedParameters>()?;

    let github_user_id = context
        .extracted_parameters
        .id
        .parse::<u64>()
        .map_err(|_| Error::InvalidUserId)?;

    let commitment_key = sha256(msg.secret);

    let commitment = USER_COMMITMENTS
        .may_load(deps.storage, github_user_id)
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG)
        .ok_or(Error::UserCommitmentNotFound(github_user_id))?;

    ensure!(
        (config.commitment_delay_min_height..config.commitment_delay_max_height)
            .contains(&(env.block.height - commitment.commitment_height)),
        Error::CommitmentExpired
    );

    ensure!(
        commitment.commitment_key == commitment_key,
        Error::InvalidCommitmentKey
    );

    // the recipient must be the one that was committed to, otherwise the reveal transaction could
    // be frontrun with a different recipient address
    ensure!(
        commitment.value == msg.recipient_address,
        Error::InvalidCommitment
    );

    USER_COMMITMENTS.remove(deps.storage, github_user_id);
    USERS
        .save(deps.storage, github_user_id, &msg.recipient_address)
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG);

    Ok(Response::new()
        .add_messages(refund_deposit(&commitment))
        .add_submessage(verify_proof_sub_msg(&config.verifier_address, msg.proof)))
}

fn reward_pr(deps: &mut DepsMut, msg: RewardPrMsg, config: &Config) -> Result<Response, Error> {
    let context = msg.proof.deserialize_context::<JsonExtractedParameters>()?;

    let body = serde_json_wasm::from_str::<PrBody>(&context.extracted_parameters.json)
        .map_err(Error::InvalidExtractedParameters)?;

    let url = msg.proof.expect_rule(JSON_BODY_RULE)?.url;

    let (org, repo, pr_id) = parse_github_api_pull_request_url(&url).ok_or(Error::InvalidPrUrl)?;

    // the proven response must belong to the requested pull request
    ensure!(body.number == pr_id, Error::InvalidPrUrl);

    let recipient_address = USERS
        .may_load(deps.storage, body.user.id)
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG)
        .ok_or(Error::UserNotFound(body.user.id))?;

    ensure!(
        url == format!(
            "https://api.github.com/repos/{}/{}/pulls/{}",
            org, repo, body.number
        ),
        Error::InvalidRepo
    );

    ensure!(body.merged, Error::PrNotMerged);

    let repo_config = REPOS
        .may_load(deps.storage, (org.to_owned(), repo.to_owned()))
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG)
        .ok_or_else(|| Error::RepoNotRegistered(Repo::from((org, repo))))?;

    ensure!(
        REWARDED_PRS
            .may_load(deps.storage, (org.to_owned(), repo.to_owned(), body.number))
            .expect(STORAGE_ACCESS_INFALLIBLE_MSG)
            .is_none(),
        Error::PrAlreadyRewarded(body.number)
    );

    // anyone can submit the proof of a merged PR; without this check, doing so before the PR is
    // labeled would mark it as rewarded without paying anything
    ensure!(
        body.labels.iter().any(|label| repo_config
            .label_configs
            .iter()
            .any(|label_config| label_config.label_id == label.id)),
        Error::NoRewards(body.number)
    );

    REWARDED_PRS
        .save(
            deps.storage,
            (org.to_owned(), repo.to_owned(), body.number),
            &(),
        )
        .expect(STORAGE_ACCESS_INFALLIBLE_MSG);

    Ok(Response::new()
        .add_submessage(verify_proof_sub_msg(&config.verifier_address, msg.proof))
        .add_submessages(body.labels.into_iter().flat_map(|label| {
            repo_config
                .label_configs
                .iter()
                .filter(move |label_config| label_config.label_id == label.id)
                .map(|label_config| {
                    let callback = RewardMsg {
                        repo: Repo {
                            org: org.to_owned(),
                            repo: repo.to_owned(),
                        },
                        pr_id,
                        user_id: body.user.id,
                        recipient_address: recipient_address.clone(),
                        reward_config: label_config.reward_config.clone(),
                    };

                    SubMsg::reply_never(
                        wasm_execute(
                            label_config.reward_contract.clone(),
                            &RewardExecuteMsg::Reward(callback),
                            vec![],
                        )
                        .expect(SERIALIZATION_INFALLIBLE_MSG),
                    )
                })
        }))
        .add_event(Event::new(event::PR_REWARD).add_attributes([
            (event::attribute::ORG, org.to_owned()),
            (event::attribute::REPO, repo.to_owned()),
            (event::attribute::PR, pr_id.to_string()),
            (event::attribute::USER, body.user.id.to_string()),
            (event::attribute::RECIPIENT, recipient_address.to_string()),
        ])))
}

#[must_use]
pub fn verify_proof_sub_msg(contract: &Addr, proof: Proof) -> SubMsg {
    SubMsg::reply_never(WasmMsg::Execute {
        contract_addr: contract.to_string(),
        msg: to_json_binary(&VerifierMsg::VerifyProof(VerifyProofMsg { proof }))
            .expect(SERIALIZATION_INFALLIBLE_MSG),
        funds: vec![],
    })
}

/// Ensures that the proof has not been used yet, and saves the checksum of it if it is new.
fn ensure_new_proof(deps: &mut DepsMut, proof: &Proof) -> Result<(), Error> {
    let proof_hash = sha256(serde_json_wasm::to_vec(&proof).expect(SERIALIZATION_INFALLIBLE_MSG));

    if EXISTING_PROOFS.has(deps.storage, proof_hash.clone()) {
        return Err(Error::ProofAlreadySubmitted);
    }

    EXISTING_PROOFS
        .save(deps.storage, proof_hash.clone(), &())
        .expect(SERIALIZATION_INFALLIBLE_MSG);

    Ok(())
}

#[cfg(test)]
mod tests {
    use cosmwasm_std::{
        testing::{message_info, mock_dependencies, mock_env, MockApi, MockQuerier, MockStorage},
        OwnedDeps,
    };

    use super::*;
    use crate::{
        models::reclaim::{ClaimInfo, CompleteClaimData, SignedClaim},
        msg::{CommitAccountMsg, CommitRepoMsg},
        state::{LabelConfig, RepoConfig, REPOS, USERS},
    };

    const GITHUB_USER_ID: u64 = 42;
    const SECRET: &[u8] = b"super secret value";

    type Deps = OwnedDeps<MockStorage, MockApi, MockQuerier>;

    fn setup() -> (Deps, Env) {
        let mut deps = mock_dependencies();
        let env = mock_env();
        let verifier = deps.api.addr_make("verifier");
        let creator = deps.api.addr_make("creator");

        instantiate(
            deps.as_mut(),
            env.clone(),
            message_info(&creator, &[]),
            InstantiateMsg {
                verifier_address: verifier,
                commitment_delay_min_height: 1,
                commitment_delay_max_height: 100,
                commitment_deposit: None,
                treasury: None,
            },
        )
        .unwrap();

        (deps, env)
    }

    fn proof(context: &str, url: &str) -> Proof {
        let rule = if url == GITHUB_USER_URL {
            USER_ID_RULE
        } else {
            JSON_BODY_RULE
        };
        let rule = to_json_string(rule).unwrap();
        Proof {
            claim_info: ClaimInfo {
                provider: "http".to_owned(),
                parameters: format!(
                    r#"{{"body":"","method":"GET","responseMatches":[{{"type":"regex","value":{rule}}}],"responseRedactions":[],"url":"{url}"}}"#
                ),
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

    fn user_proof(github_user_id: u64) -> Proof {
        proof(
            &format!(r#"{{"extractedParameters":{{"id":"{github_user_id}"}}}}"#),
            "https://api.github.com/user",
        )
    }

    fn repo_admin_proof(org: &str, repo: &str) -> Proof {
        proof(
            r#"{"extractedParameters":{"json":"{\"permissions\":{\"admin\":true}}"}}"#,
            &format!("https://api.github.com/repos/{org}/{repo}"),
        )
    }

    fn exec(deps: &mut Deps, env: &Env, msg: ExecuteMsg) -> Result<Response, Error> {
        let sender = deps.api.addr_make("sender");
        execute(deps.as_mut(), env.clone(), message_info(&sender, &[]), msg)
    }

    fn after_blocks(env: &Env, blocks: u64) -> Env {
        let mut env = env.clone();
        env.block.height += blocks;
        env
    }

    fn commit_account(deps: &mut Deps, env: &Env, recipient_address: Addr) {
        exec(
            deps,
            env,
            ExecuteMsg::CommitAccount(CommitAccountMsg {
                commitment_key: sha256(SECRET).into(),
                github_user_id: GITHUB_USER_ID,
                recipient_address,
            }),
        )
        .unwrap();
    }

    fn repo_config(deps: &Deps) -> RepoConfig {
        RepoConfig {
            label_configs: vec![LabelConfig {
                label_id: 1,
                reward_contract: deps.api.addr_make("reward"),
                reward_config: "100".to_owned(),
            }],
        }
    }

    fn commit_repo(deps: &mut Deps, env: &Env, repo: Repo, config: RepoConfig) {
        exec(
            deps,
            env,
            ExecuteMsg::CommitRepo(CommitRepoMsg {
                commitment_key: sha256(SECRET).into(),
                repo,
                config,
            }),
        )
        .unwrap();
    }

    #[test]
    fn link_account_links_committed_recipient() {
        let (mut deps, env) = setup();
        let alice = deps.api.addr_make("alice");
        commit_account(&mut deps, &env, alice.clone());

        exec(
            &mut deps,
            &after_blocks(&env, 5),
            ExecuteMsg::LinkAccount(LinkAccountMsg {
                recipient_address: alice.clone(),
                proof: user_proof(GITHUB_USER_ID),
                secret: SECRET.into(),
            }),
        )
        .unwrap();

        assert_eq!(USERS.load(&deps.storage, GITHUB_USER_ID).unwrap(), alice);
    }

    /// Finding B-1: a frontrunner copies the reveal transaction (proof + secret) from the mempool
    /// and replaces the recipient address with their own.
    #[test]
    fn link_account_rejects_recipient_different_from_commitment() {
        let (mut deps, env) = setup();
        let alice = deps.api.addr_make("alice");
        let mallory = deps.api.addr_make("mallory");
        commit_account(&mut deps, &env, alice);

        let err = exec(
            &mut deps,
            &after_blocks(&env, 5),
            ExecuteMsg::LinkAccount(LinkAccountMsg {
                recipient_address: mallory,
                proof: user_proof(GITHUB_USER_ID),
                secret: SECRET.into(),
            }),
        )
        .unwrap_err();

        assert_eq!(err, Error::InvalidCommitment);
        assert!(!USERS.has(&deps.storage, GITHUB_USER_ID));
    }

    #[test]
    fn link_repo_saves_config_for_proven_repo() {
        let (mut deps, env) = setup();
        let repo_a = Repo::from(("org", "repo-a"));
        let config = repo_config(&deps);
        commit_repo(&mut deps, &env, repo_a.clone(), config.clone());

        exec(
            &mut deps,
            &after_blocks(&env, 5),
            ExecuteMsg::LinkRepo(LinkRepoMsg {
                repo: repo_a,
                config: config.clone(),
                secret: SECRET.into(),
                repo_admin_permissions_proof: repo_admin_proof("org", "repo-a"),
            }),
        )
        .unwrap();

        assert_eq!(
            REPOS
                .load(&deps.storage, ("org".to_owned(), "repo-a".to_owned()))
                .unwrap(),
            config
        );
    }

    /// Finding B-2: an admin of `repo-a` uses their admin proof to register a config for `repo-b`.
    #[test]
    fn link_repo_rejects_repo_different_from_proof() {
        let (mut deps, env) = setup();
        let repo_a = Repo::from(("org", "repo-a"));
        let config = repo_config(&deps);
        commit_repo(&mut deps, &env, repo_a, config.clone());

        let err = exec(
            &mut deps,
            &after_blocks(&env, 5),
            ExecuteMsg::LinkRepo(LinkRepoMsg {
                repo: Repo::from(("org", "repo-b")),
                config,
                secret: SECRET.into(),
                repo_admin_permissions_proof: repo_admin_proof("org", "repo-a"),
            }),
        )
        .unwrap_err();

        assert_eq!(err, Error::InvalidRepo);
        assert!(!REPOS.has(&deps.storage, ("org".to_owned(), "repo-b".to_owned())));
    }
}
