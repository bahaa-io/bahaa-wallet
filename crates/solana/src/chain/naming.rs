use bahaa_chain::{
    Call, ChainError, DecodedCall, FeeItem, FeeLine, FeeQuote, Link, NameRecord, PlannedCall,
    Signed, Speed, Step, amount, enough,
};
use bahaa_crypto::Seed;
use bahaa_types::Address;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, Signer, Verifier, VerifyingKey};
use ruint::aliases::U256;
use serde_json::json;

use super::calls::SolanaCall;
use super::send::{MICRO, SIGNATURE_FEE, SIMULATION_LIMIT};
use super::sns::{SnsName, normalize, v2_target};
use super::{SolanaChain, bytes, signer};
use crate::programs::{
    NAME_OFFERS, NAME_SERVICE, RECORD_V2_CLASS, RECORDS, SYSTEM, derived, meta, priced,
};
use crate::rpc::{self, Account};
use crate::tx::{self, Instruction, Key};

const POST: u8 = 1;
const EDIT: u8 = 2;
const VALIDATE: u8 = 3;
const DELETE: u8 = 5;
const WRITE_ROA: u8 = 6;
const SET_PRIMARY: u8 = 6;
const SOL_RECORD: [u8; 8] = [4, 0, 0, 0, 2, b'S', b'O', b'L'];
const KEY_LENGTH: [u8; 4] = [32, 0, 0, 0];
const SIGNATURE: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SolanaLinking {
    pub record: NameRecord,
    pub link: Link,
    pub call: SolanaCall,
    pub cosigner: Option<Address>,
    pub fee: FeeQuote,
}

#[derive(Debug, PartialEq, Eq)]
enum Expect {
    Points(Key),
    Removed,
    Primary(Key),
}

#[derive(Debug, PartialEq, Eq)]
struct Change {
    instructions: Vec<Instruction>,
    watched: Key,
    cosigner: Option<Key>,
    expect: Expect,
}

impl SolanaChain {
    pub async fn find_name(&self, name: &str) -> Result<Option<NameRecord>, ChainError> {
        let name = normalize(name)?;
        Ok(self
            .sns_name(&name)
            .await?
            .map(|found| self.name_record(name, &found)))
    }

    pub async fn prepare_link(
        &self,
        account: u32,
        from: &Address,
        name: &str,
        link: Link,
    ) -> Result<SolanaLinking, ChainError> {
        let name = normalize(name)?;
        let found = self
            .sns_name(&name)
            .await?
            .ok_or(ChainError::Invalid("this name isn't registered"))?;
        let sender = bytes(from)?;
        if found.wrapped {
            return Err(ChainError::Unsupported(
                "changing an SNS name held as an NFT, unwrap it at sns.id first",
            ));
        }
        if found.owner != sender {
            return Err(ChainError::Invalid(
                "this name is held by another account, only its holder can change it",
            ));
        }
        let change = change(&found, sender, link)?;
        let blockhash = self.blockhash().await?;
        let mut keys: Vec<Key> = vec![sender, change.watched];
        let before = self.accounts(&keys, None).await?;
        let trial = with_budget(&change.instructions, SIMULATION_LIMIT, 0);
        let (units, after) = self
            .rehearse(sender, blockhash, &trial, change.watched)
            .await?;
        if !change.expect.met(after.as_ref(), &found) {
            return Err(ChainError::Rejected(
                "the name service didn't make this change in a trial run".to_owned(),
            ));
        }
        let limit = units
            .checked_add(units / 5)
            .and_then(|limit| u32::try_from(limit).ok())
            .ok_or_else(ChainError::overflow)?
            .min(SIMULATION_LIMIT);
        keys.push(found.domain);
        let price = self.price(&keys).await?.price(Speed::Normal)?;
        let instructions = with_budget(&change.instructions, limit, price);
        let message = tx::compile(sender, blockhash, &instructions)?;
        let signatures = if change.cosigner.is_some() { 2 } else { 1 };
        let paid = |state: Option<&Account>| state.map_or(0, |account| account.lamports);
        let rent = paid(after.as_ref()).saturating_sub(paid(before[1].as_ref()));
        let fee = self.link_fee(signatures, (limit, price), rent)?;
        enough(
            &self.network.native.symbol,
            fee.max().units(),
            U256::from(paid(before[0].as_ref())),
            self.network.native.decimals,
        )?;
        let zero = amount(U256::ZERO, self.network.native.decimals)?;
        let call = SolanaCall {
            planned: PlannedCall {
                step: Step::Name { name: name.clone() },
                account,
                from: *from,
                call: Call {
                    to: Address::Solana(RECORDS),
                    value: zero,
                    data: tx::transaction(&message, &vec![[0; SIGNATURE]; signatures])?,
                },
            },
            message,
            fee_max: fee.max(),
        };
        Ok(SolanaLinking {
            record: self.name_record(name, &found),
            link,
            call,
            cosigner: change.cosigner.map(Address::Solana),
            fee,
        })
    }

    pub fn sign_link(
        &self,
        linking: &SolanaLinking,
        seed: &Seed,
        cosigner: Option<(&Seed, u32)>,
    ) -> Result<Signed, ChainError> {
        let planned = &linking.call.planned;
        let owner = signer(seed, planned.account, &planned.from)?;
        let mut signatures = vec![owner.sign(&linking.call.message).to_bytes()];
        match (cosigner, &linking.cosigner) {
            (Some((seed, account)), Some(address)) => {
                let key = signer(seed, account, address)?;
                signatures.push(key.sign(&linking.call.message).to_bytes());
            }
            (None, None) => {}
            _ => return Err(ChainError::Mismatch("the second signer")),
        }
        Ok(Signed {
            id: tx::id(&signatures[0])?,
            bytes: tx::transaction(&linking.call.message, &signatures)?,
        })
    }

    pub fn decode_link(&self, signed: &Signed) -> Result<DecodedCall, ChainError> {
        let invalid = || ChainError::Invalid("not a name change this wallet can read");
        let wire = tx::read(&signed.bytes).ok_or_else(invalid)?;
        let signers = usize::from(wire.header[0]);
        if wire.versioned || wire.signatures.len() != signers || !(1..=2).contains(&signers) {
            return Err(invalid());
        }
        for (signature, key) in wire.signatures.iter().zip(&wire.keys) {
            VerifyingKey::from_bytes(key)
                .map_err(|_| invalid())?
                .verify(wire.message, &Signature::from_bytes(signature))
                .map_err(|_| ChainError::Mismatch("the signature"))?;
        }
        if tx::id(&wire.signatures[0])? != signed.id {
            return Err(invalid());
        }
        Ok(DecodedCall {
            from: Address::Solana(*wire.keys.first().ok_or_else(invalid)?),
            call: Call {
                to: Address::Solana(RECORDS),
                value: amount(U256::ZERO, self.network.native.decimals)?,
                data: tx::transaction(wire.message, &vec![[0; SIGNATURE]; signers])?,
            },
            sequence: None,
        })
    }

    fn name_record(&self, name: String, found: &SnsName) -> NameRecord {
        NameRecord {
            name,
            network: self.network.id.clone(),
            owner: Address::Solana(if found.wrapped {
                found.target
            } else {
                found.owner
            }),
            wallet: Some(Address::Solana(found.target)),
            elsewhere: false,
            expires_at: None,
            renewable: false,
            reversible: !found.wrapped && found.target == found.owner,
            clearable: false,
            target_signs: true,
        }
    }

    async fn rehearse(
        &self,
        payer: Key,
        blockhash: Key,
        instructions: &[Instruction],
        watched: Key,
    ) -> Result<(u64, Option<Account>), ChainError> {
        let message = tx::compile(payer, blockhash, instructions)?;
        let signers = usize::from(message[0]);
        let unsigned = tx::transaction(&message, &vec![[0; SIGNATURE]; signers])?;
        let reply = self
            .rpc
            .call(
                "simulateTransaction",
                json!([STANDARD.encode(unsigned), {
                    "encoding": "base64",
                    "sigVerify": false,
                    "replaceRecentBlockhash": true,
                    "commitment": "confirmed",
                    "accounts": {"addresses": [rpc::text(&watched)], "encoding": "base64"},
                }]),
            )
            .await?;
        let outcome = &reply["value"];
        if !outcome["err"].is_null() {
            return Err(ChainError::Rejected(
                "the name service refused this change in a trial run".to_owned(),
            ));
        }
        let units = rpc::count(&outcome["unitsConsumed"])?;
        let after = match outcome["accounts"].as_array().map(Vec::as_slice) {
            Some([entry]) => rpc::account(entry)?,
            _ => return Err(ChainError::malformed()),
        };
        Ok((units, after))
    }

    fn link_fee(
        &self,
        signatures: usize,
        (limit, price): (u32, u64),
        rent: u64,
    ) -> Result<FeeQuote, ChainError> {
        let native = |lamports: u64| amount(U256::from(lamports), self.network.native.decimals);
        let signed = SIGNATURE_FEE
            .checked_mul(u64::try_from(signatures).map_err(|_| ChainError::overflow())?)
            .ok_or_else(ChainError::overflow)?;
        let priority = u64::try_from((u128::from(limit) * u128::from(price)).div_ceil(MICRO))
            .map_err(|_| ChainError::overflow())?;
        let mut lines = vec![
            FeeLine {
                item: FeeItem::Signature,
                amount: native(signed)?,
            },
            FeeLine {
                item: FeeItem::Priority {
                    units: u64::from(limit),
                },
                amount: native(priority)?,
            },
        ];
        if rent > 0 {
            lines.push(FeeLine {
                item: FeeItem::Activation,
                amount: native(rent)?,
            });
        }
        let total = [signed, priority, rent]
            .into_iter()
            .try_fold(0u64, u64::checked_add)
            .ok_or_else(ChainError::overflow)?;
        FeeQuote::new(native(total)?, native(total)?, lines)
    }
}

impl Expect {
    fn met(&self, after: Option<&Account>, found: &SnsName) -> bool {
        match self {
            Self::Points(target) => {
                v2_target(after, &found.owner).is_ok_and(|read| read == Some(*target))
            }
            Self::Removed => after.is_none_or(|account| account.lamports == 0),
            Self::Primary(domain) => {
                after
                    .filter(|account| account.owner == NAME_OFFERS)
                    .and_then(|account| account.data.get(1..33))
                    == Some(domain.as_slice())
            }
        }
    }
}

fn change(found: &SnsName, sender: Key, link: Link) -> Result<Change, ChainError> {
    match link {
        Link::Renew => Err(ChainError::Unsupported(
            "renewing SNS names, they don't expire",
        )),
        Link::Primary if found.target != sender => Err(ChainError::Invalid(
            "point the name to this account before making it the account's name",
        )),
        Link::Primary => primary(found, sender),
        Link::To(to) => {
            let to = bytes(&to)?;
            if to == found.target {
                return Err(ChainError::Invalid("the name already points there"));
            }
            if to == sender {
                return unlinked(found);
            }
            VerifyingKey::from_bytes(&to)
                .map_err(|_| ChainError::Invalid("an SNS name can only point to a wallet"))?;
            Ok(pointed(found, to))
        }
        Link::Clear if !found.posted => Err(ChainError::Invalid(
            "this name isn't linked to another address",
        )),
        Link::Clear => unlinked(found),
    }
}

fn pointed(found: &SnsName, to: Key) -> Change {
    let content = [KEY_LENGTH.as_slice(), &to].concat();
    let mut write = vec![if found.posted { EDIT } else { POST }];
    write.extend(SOL_RECORD);
    write.extend(&content);
    let mut roa = vec![WRITE_ROA];
    roa.extend(&content);
    Change {
        instructions: vec![
            record_call(found, true, write, None),
            record_call(found, false, vec![VALIDATE, 1], Some(found.owner)),
            record_call(found, true, roa, None),
            record_call(found, false, vec![VALIDATE, 0], Some(to)),
        ],
        watched: found.record,
        cosigner: Some(to),
        expect: Expect::Points(to),
    }
}

fn unlinked(found: &SnsName) -> Result<Change, ChainError> {
    if found.v1.is_some_and(|old| old != found.owner) {
        return Err(ChainError::Unsupported(
            "unlinking a name that an old SNS record still points elsewhere",
        ));
    }
    Ok(Change {
        instructions: vec![record_call(found, true, vec![DELETE], None)],
        watched: found.record,
        cosigner: None,
        expect: Expect::Removed,
    })
}

fn primary(found: &SnsName, sender: Key) -> Result<Change, ChainError> {
    let chosen = derived(&[b"favourite_domain", &sender], &NAME_OFFERS)?;
    Ok(Change {
        instructions: vec![Instruction {
            program: NAME_OFFERS,
            accounts: vec![
                meta(found.domain, false, false),
                meta(chosen, false, true),
                meta(sender, true, true),
                meta(SYSTEM, false, false),
            ],
            data: vec![SET_PRIMARY],
        }],
        watched: chosen,
        cosigner: None,
        expect: Expect::Primary(found.domain),
    })
}

fn record_call(
    found: &SnsName,
    owner_signs: bool,
    data: Vec<u8>,
    verifier: Option<Key>,
) -> Instruction {
    let mut accounts = vec![
        meta(SYSTEM, false, false),
        meta(NAME_SERVICE, false, false),
        meta(found.owner, true, true),
        meta(found.record, false, true),
        meta(found.domain, false, true),
        meta(found.owner, owner_signs, true),
        meta(RECORD_V2_CLASS, false, false),
    ];
    accounts.extend(verifier.map(|key| meta(key, true, true)));
    Instruction {
        program: RECORDS,
        accounts,
        data,
    }
}

fn with_budget(instructions: &[Instruction], limit: u32, price: u64) -> Vec<Instruction> {
    let mut list = priced(limit, price).to_vec();
    list.extend_from_slice(instructions);
    list
}

#[cfg(test)]
mod tests {
    use bahaa_config::Registry;
    use bahaa_crypto::ed25519_seed;
    use bahaa_types::SolanaPath;

    use super::*;
    use crate::chain::derive;
    use crate::tx::Meta;

    fn name(posted: bool, v1: Option<Key>) -> SnsName {
        SnsName {
            domain: [1; 32],
            owner: [2; 32],
            wrapped: false,
            target: [2; 32],
            record: [3; 32],
            posted,
            v1,
        }
    }

    fn record(owner: Key, content: Key) -> Account {
        let mut data = vec![0; 96];
        data.extend([1, 0, 1, 0, 32, 0, 0, 0]);
        data.extend(owner);
        data.extend(content);
        data.extend(content);
        Account {
            lamports: 1_670_000,
            owner: NAME_SERVICE,
            executable: false,
            space: u64::try_from(data.len()).unwrap(),
            data,
        }
    }

    #[test]
    fn a_link_writes_a_sol_record_signed_by_the_holder_and_the_target() {
        let target = [9; 32];
        let fresh = pointed(&name(false, None), target);
        let datas: Vec<&[u8]> = fresh
            .instructions
            .iter()
            .map(|instruction| instruction.data.as_slice())
            .collect();
        let mut post = vec![POST, 4, 0, 0, 0, 2, b'S', b'O', b'L', 32, 0, 0, 0];
        post.extend(target);
        let mut roa = vec![WRITE_ROA, 32, 0, 0, 0];
        roa.extend(target);
        assert_eq!(datas, [post.as_slice(), &[3, 1], &roa, &[3, 0]]);
        let verifiers: Vec<Option<&Meta>> = fresh
            .instructions
            .iter()
            .map(|instruction| instruction.accounts.get(7))
            .collect();
        assert_eq!(verifiers[1], Some(&meta([2; 32], true, true)));
        assert_eq!(verifiers[3], Some(&meta(target, true, true)));
        assert_eq!(fresh.cosigner, Some(target));
        let edited = pointed(&name(true, None), target);
        assert_eq!(edited.instructions[0].data[0], EDIT);
        assert_eq!(edited.instructions[0].accounts.len(), 7);
    }

    #[test]
    fn unlinking_deletes_the_record_unless_an_old_one_points_elsewhere() {
        let found = name(true, None);
        let gone = change(&found, [2; 32], Link::Clear).unwrap();
        assert_eq!(gone.instructions[0].data, [DELETE]);
        assert!(gone.cosigner.is_none());
        assert!(matches!(
            change(&name(true, Some([8; 32])), [2; 32], Link::Clear),
            Err(ChainError::Unsupported(_))
        ));
        assert!(matches!(
            change(&name(false, None), [2; 32], Link::Clear),
            Err(ChainError::Invalid(_))
        ));
        assert!(matches!(
            change(&found, [2; 32], Link::To(Address::Solana([2; 32]))),
            Err(ChainError::Invalid(_))
        ));
        assert!(matches!(
            change(&found, [2; 32], Link::Renew),
            Err(ChainError::Unsupported(_))
        ));
        let primary = change(&found, [2; 32], Link::Primary).unwrap();
        assert_eq!(primary.instructions[0].program, NAME_OFFERS);
        assert_eq!(primary.expect, Expect::Primary([1; 32]));
    }

    #[test]
    fn the_trial_run_must_leave_exactly_the_asked_state() {
        let found = name(true, None);
        let target = [9; 32];
        assert!(Expect::Points(target).met(Some(&record([2; 32], target)), &found));
        assert!(!Expect::Points(target).met(Some(&record([2; 32], [8; 32])), &found));
        assert!(!Expect::Points(target).met(Some(&record([7; 32], target)), &found));
        assert!(Expect::Removed.met(None, &found));
        assert!(!Expect::Removed.met(Some(&record([2; 32], target)), &found));
        let mut chosen = record([2; 32], target);
        chosen.owner = NAME_OFFERS;
        chosen.data = [&[1][..], &[1; 32]].concat();
        assert!(Expect::Primary([1; 32]).met(Some(&chosen), &found));
        chosen.owner = NAME_SERVICE;
        assert!(!Expect::Primary([1; 32]).met(Some(&chosen), &found));
    }

    #[test]
    fn both_signers_sign_and_the_reader_checks_every_signature() {
        let registry = Registry::builtin().unwrap();
        let chain =
            SolanaChain::new(registry.get(&"solana".parse().unwrap()).unwrap().clone()).unwrap();
        let (holder, other) = (ed25519_seed(&[4; 32]), ed25519_seed(&[5; 32]));
        let from = derive(&holder, 0, SolanaPath::Bip44Change).unwrap();
        let to = derive(&other, 0, SolanaPath::Bip44Change).unwrap();
        let mut found = name(false, None);
        found.owner = bytes(&from).unwrap();
        let change = pointed(&found, bytes(&to).unwrap());
        let message = tx::compile(found.owner, [6; 32], &change.instructions).unwrap();
        let zero = amount(U256::ZERO, 9).unwrap();
        let linking = SolanaLinking {
            record: chain.name_record("a.sns".to_owned(), &found),
            link: Link::To(to),
            call: SolanaCall {
                planned: PlannedCall {
                    step: Step::Name {
                        name: "a.sns".to_owned(),
                    },
                    account: 0,
                    from,
                    call: Call {
                        to: Address::Solana(RECORDS),
                        value: zero,
                        data: tx::transaction(&message, &[[0; SIGNATURE]; 2]).unwrap(),
                    },
                },
                message,
                fee_max: zero,
            },
            cosigner: Some(to),
            fee: FeeQuote::new(zero, zero, Vec::new()).unwrap(),
        };
        let signed = chain
            .sign_link(&linking, &holder, Some((&other, 0)))
            .unwrap();
        let decoded = chain.decode_link(&signed).unwrap();
        assert_eq!(decoded.from, from);
        assert_eq!(decoded.call, linking.call.planned().call);
        assert!(matches!(
            chain.sign_link(&linking, &holder, None),
            Err(ChainError::Mismatch(_))
        ));
        assert!(
            chain
                .sign_link(&linking, &holder, Some((&holder, 0)))
                .is_err()
        );
        let mut forged = signed.clone();
        forged.bytes[70] ^= 1;
        assert!(chain.decode_link(&forged).is_err());
    }
}
