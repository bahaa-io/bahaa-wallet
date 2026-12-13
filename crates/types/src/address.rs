use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha3::{Digest, Keccak256};
use thiserror::Error;

use crate::{ChainFamily, hex};

const TRON_PREFIX: u8 = 0x41;
const TON_BOUNCEABLE: u8 = 0x11;
const TON_NON_BOUNCEABLE: u8 = 0x51;
const TON_TESTNET: u8 = 0x80;
pub(crate) const TON_FRIENDLY_LEN: usize = 48;
pub(crate) const TRON_LEN: usize = 34;
const ALIKE_START: usize = 4;
const ALIKE_END: usize = 4;
const ALIKE_TAIL: usize = 6;
const TON_FLAG_CHARS: usize = 2;
const SOLANA_MAX_CHARS: usize = 44;
const BITCOIN_MAX_CHARS: usize = 90;
const BASE58_MAX_CHARS: usize = 35;
const BITCOIN_PREFIX_CHARS: usize = 4;
const PUBKEY_HASH: u8 = 0x00;
const SCRIPT_HASH: u8 = 0x05;
const TEST_PUBKEY_HASH: u8 = 0x6f;
const TEST_SCRIPT_HASH: u8 = 0xc4;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Address {
    Evm([u8; 20]),
    Tron([u8; 20]),
    Ton {
        workchain: i8,
        hash: [u8; 32],
    },
    Solana([u8; 32]),
    Bitcoin {
        script: BitcoinScript,
        testnet: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BitcoinScript {
    PubkeyHash([u8; 20]),
    ScriptHash([u8; 20]),
    WitnessKeyHash([u8; 20]),
    WitnessScriptHash([u8; 32]),
    Taproot([u8; 32]),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TonContract {
    #[default]
    W5,
    V4R2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SolanaPath {
    #[default]
    Bip44Change,
    Bip44,
}

impl SolanaPath {
    pub const ALL: [Self; 2] = [Self::Bip44Change, Self::Bip44];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BitcoinType {
    Legacy,
    NestedSegwit,
    #[default]
    NativeSegwit,
    Taproot,
    LegacyUncompressed,
}

impl BitcoinType {
    pub const FOR_PHRASES: [Self; 4] = [
        Self::Legacy,
        Self::NestedSegwit,
        Self::NativeSegwit,
        Self::Taproot,
    ];
    pub const FOR_KEYS: [Self; 5] = [
        Self::Legacy,
        Self::NestedSegwit,
        Self::NativeSegwit,
        Self::Taproot,
        Self::LegacyUncompressed,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TonForm {
    pub bounceable: bool,
    pub testnet: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum AddressError {
    #[error("this is not a valid {0} address")]
    Format(ChainFamily),
    #[error("the address checksum does not match, check it for a typo")]
    Checksum,
    #[error("TON workchain must be between -128 and 127")]
    Workchain,
}

impl Address {
    pub fn parse(family: ChainFamily, text: &str) -> Result<Self, AddressError> {
        match family {
            ChainFamily::Evm => parse_evm(text),
            ChainFamily::Tron => parse_tron(text),
            ChainFamily::Ton => Self::parse_ton(text).map(|(address, _)| address),
            ChainFamily::Solana => parse_solana(text),
            ChainFamily::Bitcoin => parse_bitcoin(text),
        }
    }

    pub fn parse_ton(text: &str) -> Result<(Self, Option<TonForm>), AddressError> {
        if let Some((workchain, hash)) = text.split_once(':') {
            let workchain = workchain
                .parse::<i8>()
                .map_err(|_| AddressError::Workchain)?;
            let hash =
                hex::decode_array::<32>(hash).ok_or(AddressError::Format(ChainFamily::Ton))?;
            return Ok((Self::Ton { workchain, hash }, None));
        }
        parse_ton_friendly(text).map(|(address, form)| (address, Some(form)))
    }

    pub fn family(&self) -> ChainFamily {
        match self {
            Self::Evm(_) => ChainFamily::Evm,
            Self::Tron(_) => ChainFamily::Tron,
            Self::Ton { .. } => ChainFamily::Ton,
            Self::Solana(_) => ChainFamily::Solana,
            Self::Bitcoin { .. } => ChainFamily::Bitcoin,
        }
    }

    pub fn looks_like(&self, other: &Self) -> bool {
        self != other
            && self.family() == other.family()
            && self
                .shown()
                .iter()
                .zip(other.shown())
                .any(|(mine, theirs)| same_ends(mine, &theirs))
    }

    fn shown(&self) -> Vec<String> {
        match self {
            Self::Evm(bytes) => vec![hex::encode(bytes)],
            Self::Tron(bytes) => vec![tron_base58(bytes).chars().skip(1).collect()],
            Self::Ton { hash, .. } => {
                let mut forms = vec![hex::encode(hash)];
                for (bounceable, testnet) in
                    [(true, false), (false, false), (true, true), (false, true)]
                {
                    if let Some(friendly) = self.ton_friendly(TonForm {
                        bounceable,
                        testnet,
                    }) {
                        forms.push(friendly.chars().skip(TON_FLAG_CHARS).collect());
                    }
                }
                forms
            }
            Self::Solana(_) => vec![self.to_string()],
            Self::Bitcoin { script, .. } => {
                let skip = if script.is_witness() {
                    BITCOIN_PREFIX_CHARS
                } else {
                    1
                };
                vec![self.to_string().chars().skip(skip).collect()]
            }
        }
    }

    pub fn ton_friendly(&self, form: TonForm) -> Option<String> {
        let Self::Ton { workchain, hash } = self else {
            return None;
        };
        let mut flags = if form.bounceable {
            TON_BOUNCEABLE
        } else {
            TON_NON_BOUNCEABLE
        };
        if form.testnet {
            flags |= TON_TESTNET;
        }
        let mut bytes = Vec::with_capacity(36);
        bytes.push(flags);
        bytes.extend_from_slice(&workchain.to_be_bytes());
        bytes.extend_from_slice(hash);
        bytes.extend_from_slice(&crc16(&bytes).to_be_bytes());
        Some(URL_SAFE.encode(bytes))
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Evm(bytes) => f.write_str(&checksummed(bytes)),
            Self::Tron(bytes) => f.write_str(&tron_base58(bytes)),
            Self::Ton { workchain, hash } => write!(f, "{workchain}:{}", hex::encode(hash)),
            Self::Solana(bytes) => f.write_str(&bs58::encode(bytes).into_string()),
            Self::Bitcoin { script, testnet } => f.write_str(&bitcoin_text(*script, *testnet)),
        }
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Address({} {self})", self.family())
    }
}

impl Serialize for Address {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{}:{self}", self.family()))
    }
}

impl<'de> Deserialize<'de> for Address {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let (family, address) = text
            .split_once(':')
            .ok_or_else(|| D::Error::custom("an address needs its family, like evm:0x…"))?;
        let family = family.parse().map_err(D::Error::custom)?;
        Self::parse(family, address).map_err(D::Error::custom)
    }
}

fn parse_evm(text: &str) -> Result<Address, AddressError> {
    let invalid = AddressError::Format(ChainFamily::Evm);
    let body = text.strip_prefix("0x").ok_or(invalid)?;
    let bytes = hex::decode_array::<20>(body).ok_or(invalid)?;
    let mixed_case = body.bytes().any(|byte| byte.is_ascii_lowercase())
        && body.bytes().any(|byte| byte.is_ascii_uppercase());
    if mixed_case && checksummed(&bytes) != text {
        return Err(AddressError::Checksum);
    }
    Ok(Address::Evm(bytes))
}

fn parse_tron(text: &str) -> Result<Address, AddressError> {
    let invalid = AddressError::Format(ChainFamily::Tron);
    let data = bs58::decode(text)
        .with_check(Some(TRON_PREFIX))
        .into_vec()
        .map_err(|err| match err {
            bs58::decode::Error::InvalidChecksum { .. } => AddressError::Checksum,
            _ => invalid,
        })?;
    let bytes: [u8; 20] = data
        .get(1..)
        .and_then(|rest| rest.try_into().ok())
        .ok_or(invalid)?;
    Ok(Address::Tron(bytes))
}

fn parse_solana(text: &str) -> Result<Address, AddressError> {
    let invalid = AddressError::Format(ChainFamily::Solana);
    if text.len() > SOLANA_MAX_CHARS {
        return Err(invalid);
    }
    let bytes = bs58::decode(text).into_vec().map_err(|_| invalid)?;
    Ok(Address::Solana(bytes.try_into().map_err(|_| invalid)?))
}

impl BitcoinScript {
    pub fn is_witness(self) -> bool {
        !matches!(self, Self::PubkeyHash(_) | Self::ScriptHash(_))
    }
}

fn parse_bitcoin(text: &str) -> Result<Address, AddressError> {
    let invalid = AddressError::Format(ChainFamily::Bitcoin);
    if text.len() > BITCOIN_MAX_CHARS {
        return Err(invalid);
    }
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("bc1") || lower.starts_with("tb1") {
        let (hrp, version, program) = bech32::segwit::decode(text).map_err(|err| match err.0 {
            bech32::primitives::decode::SegwitHrpstringError::Checksum(_) => AddressError::Checksum,
            _ => invalid,
        })?;
        let testnet = if hrp == bech32::hrp::BC {
            false
        } else if hrp == bech32::hrp::TB {
            true
        } else {
            return Err(invalid);
        };
        let script = match (version.to_u8(), program.len()) {
            (0, 20) => BitcoinScript::WitnessKeyHash(program.try_into().map_err(|_| invalid)?),
            (0, 32) => BitcoinScript::WitnessScriptHash(program.try_into().map_err(|_| invalid)?),
            (1, 32) => BitcoinScript::Taproot(program.try_into().map_err(|_| invalid)?),
            _ => return Err(invalid),
        };
        return Ok(Address::Bitcoin { script, testnet });
    }
    if text.len() > BASE58_MAX_CHARS {
        return Err(invalid);
    }
    let data = bs58::decode(text)
        .with_check(None)
        .into_vec()
        .map_err(|err| match err {
            bs58::decode::Error::InvalidChecksum { .. } => AddressError::Checksum,
            _ => invalid,
        })?;
    let (version, hash) = data.split_first().ok_or(invalid)?;
    let hash: [u8; 20] = hash.try_into().map_err(|_| invalid)?;
    let (script, testnet) = match *version {
        PUBKEY_HASH => (BitcoinScript::PubkeyHash(hash), false),
        SCRIPT_HASH => (BitcoinScript::ScriptHash(hash), false),
        TEST_PUBKEY_HASH => (BitcoinScript::PubkeyHash(hash), true),
        TEST_SCRIPT_HASH => (BitcoinScript::ScriptHash(hash), true),
        _ => return Err(invalid),
    };
    Ok(Address::Bitcoin { script, testnet })
}

fn bitcoin_text(script: BitcoinScript, testnet: bool) -> String {
    let hrp = if testnet {
        bech32::hrp::TB
    } else {
        bech32::hrp::BC
    };
    let legacy = |version: u8, hash: &[u8; 20]| {
        let mut data = vec![version];
        data.extend_from_slice(hash);
        bs58::encode(data).with_check().into_string()
    };
    let witness =
        |version, program: &[u8]| bech32::segwit::encode(hrp, version, program).unwrap_or_default();
    match script {
        BitcoinScript::PubkeyHash(hash) => legacy(
            if testnet {
                TEST_PUBKEY_HASH
            } else {
                PUBKEY_HASH
            },
            &hash,
        ),
        BitcoinScript::ScriptHash(hash) => legacy(
            if testnet {
                TEST_SCRIPT_HASH
            } else {
                SCRIPT_HASH
            },
            &hash,
        ),
        BitcoinScript::WitnessKeyHash(hash) => witness(bech32::segwit::VERSION_0, &hash),
        BitcoinScript::WitnessScriptHash(hash) => witness(bech32::segwit::VERSION_0, &hash),
        BitcoinScript::Taproot(key) => witness(bech32::segwit::VERSION_1, &key),
    }
}

fn parse_ton_friendly(text: &str) -> Result<(Address, TonForm), AddressError> {
    let invalid = AddressError::Format(ChainFamily::Ton);
    let url_safe = text.contains(['-', '_']);
    let standard = text.contains(['+', '/']);
    if text.len() != TON_FRIENDLY_LEN || (url_safe && standard) {
        return Err(invalid);
    }
    let bytes = if url_safe {
        URL_SAFE.decode(text)
    } else {
        STANDARD.decode(text)
    }
    .map_err(|_| invalid)?;
    let (body, checksum) = bytes.split_at_checked(34).ok_or(invalid)?;
    if checksum != crc16(body).to_be_bytes() {
        return Err(AddressError::Checksum);
    }
    let bounceable = match body[0] & !TON_TESTNET {
        TON_BOUNCEABLE => true,
        TON_NON_BOUNCEABLE => false,
        _ => return Err(invalid),
    };
    let form = TonForm {
        bounceable,
        testnet: body[0] & TON_TESTNET != 0,
    };
    let workchain = i8::from_be_bytes([body[1]]);
    let hash: [u8; 32] = body[2..].try_into().map_err(|_| invalid)?;
    Ok((Address::Ton { workchain, hash }, form))
}

fn checksummed(bytes: &[u8; 20]) -> String {
    let lower = hex::encode(bytes);
    let hash = Keccak256::digest(lower.as_bytes());
    let mut out = String::with_capacity(42);
    out.push_str("0x");
    for (index, c) in lower.chars().enumerate() {
        let byte = hash[index / 2];
        let nibble = if index % 2 == 0 {
            byte >> 4
        } else {
            byte & 0x0f
        };
        out.push(if nibble >= 8 {
            c.to_ascii_uppercase()
        } else {
            c
        });
    }
    out
}

fn tron_base58(bytes: &[u8; 20]) -> String {
    let mut data = Vec::with_capacity(21);
    data.push(TRON_PREFIX);
    data.extend_from_slice(bytes);
    bs58::encode(data).with_check().into_string()
}

fn same_ends(mine: &str, theirs: &str) -> bool {
    let long = mine.len().min(theirs.len()) >= ALIKE_START + ALIKE_TAIL;
    long && (mine.get(..ALIKE_START) == theirs.get(..ALIKE_START)
        && tail(mine, ALIKE_END) == tail(theirs, ALIKE_END)
        || tail(mine, ALIKE_TAIL) == tail(theirs, ALIKE_TAIL))
}

fn tail(text: &str, length: usize) -> Option<&str> {
    text.get(text.len().checked_sub(length)?..)
}

fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for byte in data {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x1021
            };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evm(text: &str) -> Result<Address, AddressError> {
        Address::parse(ChainFamily::Evm, text)
    }

    #[test]
    fn eip55_vectors_round_trip() {
        for text in [
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            "0xfB6916095ca1df60bB79Ce92cE3Ea74c37c5d359",
            "0xdbF03B407c01E7cD3CBea99509d93f8DDDC8C6FB",
            "0xD1220A0cf47c7B9Be7A2E6BA89F429762e7b9aDb",
            "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266",
        ] {
            assert_eq!(evm(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn single_case_evm_addresses_are_accepted_and_checksummed() {
        let lower = evm("0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed").unwrap();
        let upper = evm("0x5AAEB6053F3E94C9B9A09F33669435E7EF1BEAED").unwrap();
        assert_eq!(lower, upper);
        assert_eq!(
            lower.to_string(),
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed"
        );
    }

    #[test]
    fn a_wrong_evm_checksum_is_a_typo() {
        assert_eq!(
            evm("0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAeD"),
            Err(AddressError::Checksum)
        );
        assert_eq!(
            evm("0x5AAeb6053F3E94C9b9A09f33669435E7Ef1BeAed"),
            Err(AddressError::Checksum)
        );
    }

    #[test]
    fn rejects_malformed_evm_addresses() {
        for text in [
            "",
            "5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            "0X5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeA",
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed00",
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAeg",
            " 0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
        ] {
            assert_eq!(
                evm(text),
                Err(AddressError::Format(ChainFamily::Evm)),
                "{text:?}"
            );
        }
    }

    #[test]
    fn tron_addresses_match_known_bytes() {
        let usdt = Address::parse(ChainFamily::Tron, "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t").unwrap();
        let Address::Tron(bytes) = usdt else {
            panic!("not tron")
        };
        assert_eq!(
            hex::encode(&bytes),
            "a614f803b6fd780986a42c78ec9c7f77e6ded13c"
        );
        assert_eq!(usdt.to_string(), "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t");
        assert_eq!(
            Address::Tron([0; 20]).to_string(),
            "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb"
        );
    }

    #[test]
    fn rejects_tron_typos_and_other_chains() {
        let tron = |text| Address::parse(ChainFamily::Tron, text);
        assert_eq!(
            tron("TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6u"),
            Err(AddressError::Checksum)
        );
        assert_eq!(
            tron("1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"),
            Err(AddressError::Format(ChainFamily::Tron))
        );
        assert_eq!(
            tron("TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj60"),
            Err(AddressError::Format(ChainFamily::Tron))
        );
        assert_eq!(tron(""), Err(AddressError::Format(ChainFamily::Tron)));
    }

    #[test]
    fn ton_friendly_and_raw_forms_are_the_same_account() {
        let (friendly, form) =
            Address::parse_ton("0QBi-dfmY12lN3xLE4b1-C3jBvOsIIGQEro3kKnbbm6qWOMF").unwrap();
        assert_eq!(
            form,
            Some(TonForm {
                bounceable: false,
                testnet: true
            })
        );
        let (raw, none) = Address::parse_ton(
            "0:62F9D7E6635DA5377C4B1386F5F82DE306F3AC20819012BA3790A9DB6E6EAA58",
        )
        .unwrap();
        assert_eq!(none, None);
        assert_eq!(friendly, raw);
        assert_eq!(
            raw.to_string(),
            "0:62f9d7e6635da5377c4b1386f5f82de306f3ac20819012ba3790a9db6e6eaa58"
        );
    }

    #[test]
    fn ton_friendly_forms_round_trip() {
        for text in [
            "EQCD39VS5jcptHL8vMjEXrzGaRcCVYto7HUn4bpAOg8xqB2N",
            "EQCxE6mUtQJKFnGfaROTKOt1lZbDiiX1kCixRv7Nw2Id_sDs",
            "0QBi-dfmY12lN3xLE4b1-C3jBvOsIIGQEro3kKnbbm6qWOMF",
        ] {
            let (address, form) = Address::parse_ton(text).unwrap();
            assert_eq!(address.ton_friendly(form.unwrap()).unwrap(), text);
        }
        let (address, _) =
            Address::parse_ton("EQCD39VS5jcptHL8vMjEXrzGaRcCVYto7HUn4bpAOg8xqB2N").unwrap();
        let wallet = TonForm {
            bounceable: false,
            testnet: false,
        };
        assert!(address.ton_friendly(wallet).unwrap().starts_with("UQ"));
    }

    #[test]
    fn ton_accepts_either_base64_alphabet_but_not_both() {
        let standard = "0QBi+dfmY12lN3xLE4b1+C3jBvOsIIGQEro3kKnbbm6qWOMF";
        let url_safe = "0QBi-dfmY12lN3xLE4b1-C3jBvOsIIGQEro3kKnbbm6qWOMF";
        assert_eq!(Address::parse_ton(standard), Address::parse_ton(url_safe));
        let mixed = "0QBi+dfmY12lN3xLE4b1-C3jBvOsIIGQEro3kKnbbm6qWOMF";
        assert_eq!(
            Address::parse_ton(mixed),
            Err(AddressError::Format(ChainFamily::Ton))
        );
    }

    #[test]
    fn rejects_ton_typos_and_bad_forms() {
        assert_eq!(
            Address::parse_ton("EQCD39VS5jcptHL8vMjEXrzGaRcCVYto7HUn4bpAOg8xqB2M"),
            Err(AddressError::Checksum)
        );
        assert_eq!(
            Address::parse_ton(
                "300:62f9d7e6635da5377c4b1386f5f82de306f3ac20819012ba3790a9db6e6eaa58"
            ),
            Err(AddressError::Workchain)
        );
        for text in [
            "",
            "0:62f9",
            "EQCD39VS5jcptHL8vMjEXrzGaRcCVYto7HUn4bpAOg8xqB2",
            "0:zzf9d7e6635da5377c4b1386f5f82de306f3ac20819012ba3790a9db6e6eaa58",
        ] {
            assert_eq!(
                Address::parse_ton(text),
                Err(AddressError::Format(ChainFamily::Ton)),
                "{text:?}"
            );
        }
    }

    #[test]
    fn stored_addresses_carry_their_family() {
        let samples = [
            Address::parse(
                ChainFamily::Evm,
                "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            )
            .unwrap(),
            Address::parse(ChainFamily::Tron, "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t").unwrap(),
            Address::parse_ton("EQCD39VS5jcptHL8vMjEXrzGaRcCVYto7HUn4bpAOg8xqB2N")
                .unwrap()
                .0,
            Address::parse(ChainFamily::Solana, SOL_MINT).unwrap(),
            Address::parse(
                ChainFamily::Bitcoin,
                "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4",
            )
            .unwrap(),
        ];
        for address in samples {
            let json = serde_json::to_string(&address).unwrap();
            assert!(json.starts_with(&format!("\"{}:", address.family())));
            assert_eq!(serde_json::from_str::<Address>(&json).unwrap(), address);
        }
        for bad in [
            "\"0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed\"",
            "\"tron:0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed\"",
            "\"btc:1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa\"",
        ] {
            assert!(serde_json::from_str::<Address>(bad).is_err(), "{bad}");
        }
    }

    const SOL_MINT: &str = "So11111111111111111111111111111111111111112";

    #[test]
    fn solana_addresses_are_32_bytes_in_base58() {
        let solana = |text: &str| Address::parse(ChainFamily::Solana, text);
        let mint = solana(SOL_MINT).unwrap();
        assert_eq!(
            mint,
            Address::Solana(
                hex::decode_array(
                    "069b8857feab8184fb687f634618c035dac439dc1aeb3b5598a0f00000000001"
                )
                .unwrap()
            )
        );
        assert_eq!(mint.to_string(), SOL_MINT);
        assert_eq!(
            solana("11111111111111111111111111111111").unwrap(),
            Address::Solana([0; 32])
        );
        for bad in [
            "",
            "1111111111111111111111111111111",
            "So1111111111111111111111111111111111111111",
            "So111111111111111111111111111111111111111112",
            "So11111111111111111111111111111111111111110",
            "So1111111111111111111111111111111111111111O",
            "So1111111111111111111111111111111111111111l",
            " So11111111111111111111111111111111111111112",
            &"z".repeat(1000),
        ] {
            assert_eq!(
                solana(bad),
                Err(AddressError::Format(ChainFamily::Solana)),
                "{bad:?}"
            );
        }
    }

    fn bitcoin(text: &str) -> Result<Address, AddressError> {
        Address::parse(ChainFamily::Bitcoin, text)
    }

    #[test]
    fn bitcoin_addresses_of_every_kind_match_the_bip_examples() {
        let cases: [(&str, BitcoinScript, bool); 7] = [
            (
                "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa",
                BitcoinScript::PubkeyHash(
                    hex::decode_array("62e907b15cbf27d5425399ebf6f0fb50ebb88f18").unwrap(),
                ),
                false,
            ),
            (
                "3J98t1WpEZ73CNmQviecrnyiWrnqRhWNLy",
                BitcoinScript::ScriptHash(
                    hex::decode_array("b472a266d0bd89c13706a4132ccfb16f7c3b9fcb").unwrap(),
                ),
                false,
            ),
            (
                "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4",
                BitcoinScript::WitnessKeyHash(
                    hex::decode_array("751e76e8199196d454941c45d1b3a323f1433bd6").unwrap(),
                ),
                false,
            ),
            (
                "bc1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3qccfmv3",
                BitcoinScript::WitnessScriptHash(
                    hex::decode_array(
                        "1863143c14c5166804bd19203356da136c985678cd4d27a1b8c6329604903262",
                    )
                    .unwrap(),
                ),
                false,
            ),
            (
                "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr",
                BitcoinScript::Taproot(
                    hex::decode_array(
                        "a60869f0dbcf1dc659c9cecbaf8050135ea9e8cdc487053f1dc6880949dc684c",
                    )
                    .unwrap(),
                ),
                false,
            ),
            (
                "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx",
                BitcoinScript::WitnessKeyHash(
                    hex::decode_array("751e76e8199196d454941c45d1b3a323f1433bd6").unwrap(),
                ),
                true,
            ),
            (
                "mipcBbFg9gMiCh81Kj8tqqdgoZub1ZJRfn",
                BitcoinScript::PubkeyHash(
                    hex::decode_array("243f1394f44554f4ce3fd68649c19adc483ce924").unwrap(),
                ),
                true,
            ),
        ];
        for (text, script, testnet) in cases {
            let address = bitcoin(text).unwrap();
            assert_eq!(address, Address::Bitcoin { script, testnet }, "{text}");
            assert_eq!(address.to_string(), text);
        }
        assert_eq!(
            bitcoin("BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4")
                .unwrap()
                .to_string(),
            "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4"
        );
    }

    #[test]
    fn bitcoin_typos_and_unknown_forms_are_refused() {
        for text in [
            "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t5",
            "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNb",
        ] {
            assert_eq!(bitcoin(text), Err(AddressError::Checksum), "{text}");
        }
        for text in [
            "",
            "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3T4",
            "bc1zw508d6qejxtdg4y5r3zarvaryvaxxpcs",
            "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080",
            "BC130XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ7ZWS8R",
            "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t",
            &"1".repeat(200),
        ] {
            assert_eq!(
                bitcoin(text),
                Err(AddressError::Format(ChainFamily::Bitcoin)),
                "{text}"
            );
        }
    }

    #[test]
    fn bitcoin_look_alikes_are_compared_after_the_common_prefix() {
        let first = bitcoin("bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4").unwrap();
        assert_eq!(first.shown(), ["w508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4"]);
        let legacy = bitcoin("1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa").unwrap();
        assert_eq!(legacy.shown(), ["A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"]);
    }

    #[test]
    fn families_never_mix() {
        let evm_text = "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed";
        assert!(Address::parse(ChainFamily::Tron, evm_text).is_err());
        assert!(Address::parse(ChainFamily::Ton, evm_text).is_err());
        assert!(Address::parse(ChainFamily::Solana, evm_text).is_err());
        assert!(Address::parse(ChainFamily::Solana, "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t").is_err());
        assert!(
            Address::parse(
                ChainFamily::Solana,
                "EQCD39VS5jcptHL8vMjEXrzGaRcCVYto7HUn4bpAOg8xqB2N"
            )
            .is_err()
        );
        assert!(Address::parse(ChainFamily::Ton, SOL_MINT).is_err());
        assert!(Address::parse(ChainFamily::Evm, "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t").is_err());
        assert_ne!(Address::Evm([7; 20]), Address::Tron([7; 20]));
        assert_eq!(Address::Tron([7; 20]).family(), ChainFamily::Tron);
    }

    #[test]
    fn look_alikes_share_how_an_address_starts_and_ends() {
        let evm = |text: &str| Address::parse(ChainFamily::Evm, text).unwrap();
        let real = evm("0x55d398326f99059fF775485246999027B3197955");
        assert!(real.looks_like(&evm("0x55d3000000000000000000000000000000007955")));
        assert!(!real.looks_like(&real));
        assert!(!real.looks_like(&evm("0x55d3000000000000000000000000000000007956")));
        assert!(!real.looks_like(&evm("0x55d4000000000000000000000000000000007955")));
        assert!(real.looks_like(&evm("0x0000000000000000000000000000000000197955")));
        assert!(!real.looks_like(&Address::Tron(
            *b"\x55\xd3\x98\x32\x6f\x99\x05\x9f\xf7\x75\x48\x52\x46\x99\x90\x27\xb3\x19\x79\x55"
        )));
        let solana = |text: &str| Address::parse(ChainFamily::Solana, text).unwrap();
        let mint = solana(SOL_MINT);
        assert_eq!(mint.shown(), [SOL_MINT]);
        assert!(mint.looks_like(&solana("So11Hx2B9WCmUf1N7J5fWKMnDJ7sYfFHqAThVEz1112")));
        assert!(!mint.looks_like(&solana("So12Hx2B9WCmUf1N7J5fWKMnDJ7sYfFHqAThVEz1112")));
    }

    #[test]
    fn each_family_is_compared_as_people_see_it() {
        let tron = Address::parse(ChainFamily::Tron, "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t").unwrap();
        assert_eq!(tron.shown(), ["R7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t"]);
        let shown = "R7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t";
        assert!(same_ends(shown, "R7NHxxxxxxxxxxxxxxxxxxxxxxxxxLj6t"));
        assert!(!same_ends(shown, "r7NHxxxxxxxxxxxxxxxxxxxxxxxxxLj6t"));
        assert!(same_ends(shown, "R7NHxxxxxxxxxxxxxxxxxxxxxxxxLj6t"));
        assert!(same_ends(shown, "xxxxxxxxxxxxxxxxxxxxxxxxxxxgjLj6t"));
        assert!(!same_ends("R7NHLj6", "R7NHLj6"));
        let wallet = Address::parse(
            ChainFamily::Ton,
            "EQCD39VS5jcptHL8vMjEXrzGaRcCVYto7HUn4bpAOg8xqB2N",
        )
        .unwrap();
        let forms = wallet.shown();
        assert_eq!(forms.len(), 5);
        assert_eq!(forms[0].len(), 64);
        assert_eq!(forms[1], "CD39VS5jcptHL8vMjEXrzGaRcCVYto7HUn4bpAOg8xqB2N");
        assert!(
            forms[2..]
                .iter()
                .all(|form| form.len() == TON_FRIENDLY_LEN - TON_FLAG_CHARS)
        );
        let Address::Ton { workchain, hash } = wallet else {
            panic!("not TON");
        };
        let mut middle = hash;
        middle[4..28].fill(0);
        assert!(wallet.looks_like(&Address::Ton {
            workchain,
            hash: middle
        }));
        let mut ends = hash;
        ends[0] ^= 1;
        ends[31] ^= 1;
        assert!(!wallet.looks_like(&Address::Ton {
            workchain,
            hash: ends
        }));
    }
}
