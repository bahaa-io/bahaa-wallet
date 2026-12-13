use std::fmt;
use std::fs::DirBuilder;
use std::path::{Path, PathBuf};

use bahaa_crypto::{
    ExposeSecret, KeyError, Mnemonic, MnemonicError, SecretString, Seed, TonMnemonic,
    TonPhraseError, WordCount,
};
use bahaa_store::StoreKey;
use bahaa_types::{Address, BitcoinType, ChainFamily, SolanaPath, TonContract, hex};
use bahaa_vault::{KdfParams, Vault, VaultError};
use thiserror::Error;

use crate::payload::{self, Contents, Entry, Phrase};

const SAME_VAULT: &[u8] = b"bahaa same vault";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WalletId(u32);

impl WalletId {
    pub fn value(self) -> u32 {
        self.0
    }
}

#[cfg(test)]
pub(crate) fn test_wallet(id: u32) -> WalletId {
    WalletId(id)
}

impl fmt::Display for WalletId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalletInfo {
    pub id: WalletId,
    pub name: Option<String>,
    pub words: Option<WordCount>,
    pub passphrase: bool,
    pub kind: WalletKind,
    pub ton: Option<TonContract>,
    pub solana: Option<SolanaPath>,
    pub bitcoin: Option<BitcoinType>,
    pub counted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalletKind {
    Bip39,
    Ton,
    Key(ChainFamily),
    Watch(ChainFamily),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhraseKind {
    Bip39,
    Ton,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewPhrase {
    #[default]
    Twelve,
    TwentyFour,
}

impl NewPhrase {
    fn words(self) -> WordCount {
        match self {
            Self::Twelve => WordCount::Twelve,
            Self::TwentyFour => WordCount::TwentyFour,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum KeyringError {
    #[error("no wallet has been set up on this device yet")]
    NoVault,
    #[error("a wallet vault already exists here")]
    AlreadyExists,
    #[error("the wallet is locked")]
    Locked,
    #[error("wrong password")]
    WrongPassword,
    #[error("this wallet is already in the vault")]
    Duplicate,
    #[error("there is no such wallet")]
    UnknownWallet,
    #[error("the vault holds at most 64 wallets")]
    TooManyWallets,
    #[error("the passphrase is too long")]
    PassphraseTooLong,
    #[error("the vault contents are damaged")]
    Damaged,
    #[error("this vault was written by a newer Bahaa Wallet, update the app")]
    Newer,
    #[error(
        "these words work both as a TON phrase and as a multi-chain phrase, choose which app made them"
    )]
    Ambiguous,
    #[error("TON recovery phrases with a password are not supported yet")]
    TonPassphrase,
    #[error("this wallet has no TON account")]
    NoTon,
    #[error("only recovery phrases have a Solana path")]
    NoSolana,
    #[error("this wallet has no Bitcoin account")]
    NoBitcoin,
    #[error("only single private keys have uncompressed addresses")]
    PhraseUncompressed,
    #[error("this is a watch-only wallet, it has no keys")]
    WatchOnly,
    #[error("only a watch-only wallet can be left out of the total")]
    AlwaysCounted,
    #[error(transparent)]
    Key(#[from] KeyError),
    #[error(transparent)]
    TonPhrase(#[from] TonPhraseError),
    #[error(transparent)]
    Vault(VaultError),
    #[error(transparent)]
    Mnemonic(#[from] MnemonicError),
}

impl From<VaultError> for KeyringError {
    fn from(err: VaultError) -> Self {
        match err {
            VaultError::WrongPassword => Self::WrongPassword,
            VaultError::Io(std::io::ErrorKind::NotFound) => Self::NoVault,
            other => Self::Vault(other),
        }
    }
}

pub struct Keyring {
    path: PathBuf,
    params: KdfParams,
    session: Option<Session>,
}

struct Session {
    vault: Vault,
    contents: Contents,
    seeds: Vec<Option<Seed>>,
}

impl Keyring {
    pub fn new(path: impl Into<PathBuf>, params: KdfParams) -> Self {
        Self {
            path: path.into(),
            params,
            session: None,
        }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn is_unlocked(&self) -> bool {
        self.session.is_some()
    }

    pub fn create(&mut self, password: &[u8]) -> Result<(), KeyringError> {
        if self.exists() {
            return Err(KeyringError::AlreadyExists);
        }
        if let Some(parent) = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            private_dir(parent)?;
        }
        let session = Session {
            vault: Vault::create(password, self.params)?,
            contents: Contents {
                next_id: 1,
                entries: Vec::new(),
            },
            seeds: Vec::new(),
        };
        persist(&self.path, &session)?;
        self.session = Some(session);
        Ok(())
    }

    pub fn unlock(&mut self, password: &[u8]) -> Result<(), KeyringError> {
        let file = bahaa_vault::read(&self.path)?;
        let (vault, payload) = Vault::open(&file, password)?;
        let contents = payload::decode(payload.expose_secret())?;
        let seeds = contents
            .entries
            .iter()
            .map(|entry| seed(&entry.phrase))
            .collect::<Result<_, _>>()?;
        self.session = Some(Session {
            vault,
            contents,
            seeds,
        });
        Ok(())
    }

    pub fn lock(&mut self) {
        self.session = None;
    }

    pub fn store_key(&self) -> Result<StoreKey, KeyringError> {
        let vault = &self.session()?.vault;
        Ok(StoreKey::new(
            vault.subkey(b"bahaa store names")?,
            vault.subkey(b"bahaa store data")?,
        ))
    }

    pub fn wallets(&self) -> Result<Vec<WalletInfo>, KeyringError> {
        Ok(self
            .session()?
            .contents
            .entries
            .iter()
            .map(|entry| {
                let (words, passphrase) = match &entry.phrase {
                    Phrase::Bip39 {
                        mnemonic,
                        passphrase,
                        ..
                    } => (
                        Some(mnemonic.word_count()),
                        !passphrase.expose_secret().is_empty(),
                    ),
                    Phrase::Ton { .. } => (Some(WordCount::TwentyFour), false),
                    Phrase::Key { .. }
                    | Phrase::TonKey { .. }
                    | Phrase::BitcoinKey { .. }
                    | Phrase::Watch { .. } => (None, false),
                };
                let kind = kind_of(&entry.phrase);
                WalletInfo {
                    id: WalletId(entry.id),
                    name: None,
                    words,
                    passphrase,
                    kind,
                    ton: entry.phrase.contract(),
                    solana: entry.phrase.solana_path(),
                    bitcoin: entry.phrase.bitcoin_type(),
                    counted: entry.phrase.counted(),
                }
            })
            .collect())
    }

    pub fn generate(
        &mut self,
        words: NewPhrase,
        passphrase: &str,
    ) -> Result<(WalletId, SecretString), KeyringError> {
        self.session()?;
        let mnemonic = Mnemonic::generate(words.words())?;
        let phrase = mnemonic.phrase();
        let id = self.add(bip39(mnemonic, passphrase, true)?)?;
        Ok((id, phrase))
    }

    pub fn import(&mut self, phrase: &str, passphrase: &str) -> Result<WalletId, KeyringError> {
        self.session()?;
        self.add(parse(phrase, passphrase, None)?)
    }

    pub fn import_key(
        &mut self,
        text: &str,
        family: ChainFamily,
    ) -> Result<WalletId, KeyringError> {
        self.session()?;
        self.add(key_phrase(text, family)?)
    }

    pub fn watch(&mut self, address: Address, counted: bool) -> Result<WalletId, KeyringError> {
        self.session()?;
        self.add(Phrase::Watch { address, counted })
    }

    pub fn import_as(
        &mut self,
        phrase: &str,
        passphrase: &str,
        kind: PhraseKind,
    ) -> Result<WalletId, KeyringError> {
        self.session()?;
        self.add(parse(phrase, passphrase, Some(kind))?)
    }

    pub fn set_ton_contract(
        &mut self,
        id: WalletId,
        contract: TonContract,
    ) -> Result<(), KeyringError> {
        self.edit(id, contract, Phrase::contract_mut, KeyringError::NoTon)
    }

    pub fn set_solana_path(&mut self, id: WalletId, path: SolanaPath) -> Result<(), KeyringError> {
        self.edit(id, Some(path), Phrase::solana_mut, KeyringError::NoSolana)
    }

    pub fn set_bitcoin_type(
        &mut self,
        id: WalletId,
        kind: BitcoinType,
    ) -> Result<(), KeyringError> {
        let session = self.session()?;
        let phrase = &session.contents.entries[session.index(id)?].phrase;
        if kind == BitcoinType::LegacyUncompressed && matches!(phrase, Phrase::Bip39 { .. }) {
            return Err(KeyringError::PhraseUncompressed);
        }
        self.edit(id, Some(kind), Phrase::bitcoin_mut, KeyringError::NoBitcoin)
    }

    pub fn undetected(&self, family: ChainFamily) -> Result<Vec<WalletId>, KeyringError> {
        Ok(self
            .session()?
            .contents
            .entries
            .iter()
            .filter(|entry| entry.phrase.undetected(family))
            .map(|entry| WalletId(entry.id))
            .collect())
    }

    pub fn set_counted(&mut self, id: WalletId, counted: bool) -> Result<(), KeyringError> {
        self.edit(
            id,
            counted,
            Phrase::counted_mut,
            KeyringError::AlwaysCounted,
        )
    }

    pub fn watched(&self, id: WalletId) -> Result<Option<Address>, KeyringError> {
        let session = self.session()?;
        Ok(session.contents.entries[session.index(id)?]
            .phrase
            .watched())
    }

    pub fn remove(&mut self, id: WalletId) -> Result<(), KeyringError> {
        let path = self.path.clone();
        let session = self.session_mut()?;
        let index = session.index(id)?;
        let entry = session.contents.entries.remove(index);
        let seed = session.seeds.remove(index);
        if let Err(err) = persist(&path, session) {
            session.contents.entries.insert(index, entry);
            session.seeds.insert(index, seed);
            return Err(err);
        }
        Ok(())
    }

    pub fn seed(&self, id: WalletId) -> Result<&Seed, KeyringError> {
        let session = self.session()?;
        session.seeds[session.index(id)?]
            .as_ref()
            .ok_or(KeyringError::WatchOnly)
    }

    pub fn check_password(&self, password: &[u8]) -> Result<(), KeyringError> {
        self.session()?;
        self.verify(password)
    }

    pub fn reveal(&self, id: WalletId, password: &[u8]) -> Result<SecretString, KeyringError> {
        let session = self.session()?;
        let index = session.index(id)?;
        self.verify(password)?;
        Ok(match &session.contents.entries[index].phrase {
            Phrase::Bip39 { mnemonic, .. } => mnemonic.phrase(),
            Phrase::Ton { mnemonic, .. } => mnemonic.phrase(),
            Phrase::Key {
                key,
                family: ChainFamily::Solana,
            } => SecretString::from(bahaa_crypto::solana_keypair(key).to_string()),
            Phrase::BitcoinKey { key, kind } => SecretString::from(
                bahaa_crypto::bitcoin_wif(key, *kind != Some(BitcoinType::LegacyUncompressed))
                    .to_string(),
            ),
            Phrase::Key { key, .. } | Phrase::TonKey { key, .. } => {
                SecretString::from(hex::encode(&**key))
            }
            Phrase::Watch { .. } => return Err(KeyringError::WatchOnly),
        })
    }

    pub fn change_password(&mut self, old: &[u8], new: &[u8]) -> Result<(), KeyringError> {
        self.session()?;
        self.verify(old)?;
        let path = self.path.clone();
        let params = self.params;
        let session = self.session_mut()?;
        let previous = session.vault.params();
        session.vault.change_password(new, params)?;
        if let Err(err) = persist(&path, session) {
            session.vault.change_password(old, previous)?;
            return Err(err);
        }
        Ok(())
    }

    fn add(&mut self, phrase: Phrase) -> Result<WalletId, KeyringError> {
        let path = self.path.clone();
        let session = self.session_mut()?;
        let seed = seed(&phrase)?;
        if session
            .contents
            .entries
            .iter()
            .zip(&session.seeds)
            .any(|(entry, known)| same(&entry.phrase, known.as_ref(), &phrase, seed.as_ref()))
        {
            return Err(KeyringError::Duplicate);
        }
        let id = session.contents.next_id;
        let next = id.checked_add(1).ok_or(KeyringError::TooManyWallets)?;
        session.contents.entries.push(Entry { id, phrase });
        session.seeds.push(seed);
        session.contents.next_id = next;
        if let Err(err) = persist(&path, session) {
            session.contents.entries.pop();
            session.seeds.pop();
            session.contents.next_id = id;
            return Err(err);
        }
        Ok(WalletId(id))
    }

    fn edit<V>(
        &mut self,
        id: WalletId,
        value: V,
        field: impl Fn(&mut Phrase) -> Option<&mut V>,
        missing: KeyringError,
    ) -> Result<(), KeyringError> {
        let path = self.path.clone();
        let session = self.session_mut()?;
        let index = session.index(id)?;
        let current = field(&mut session.contents.entries[index].phrase).ok_or(missing)?;
        let previous = std::mem::replace(current, value);
        if let Err(err) = persist(&path, session) {
            if let Some(current) = field(&mut session.contents.entries[index].phrase) {
                *current = previous;
            }
            return Err(err);
        }
        Ok(())
    }

    fn verify(&self, password: &[u8]) -> Result<(), KeyringError> {
        let session = self.session()?;
        let file = bahaa_vault::read(&self.path)?;
        let (opened, _) = Vault::open(&file, password)?;
        if opened.subkey(SAME_VAULT)? != session.vault.subkey(SAME_VAULT)? {
            return Err(KeyringError::WrongPassword);
        }
        Ok(())
    }

    fn session(&self) -> Result<&Session, KeyringError> {
        self.session.as_ref().ok_or(KeyringError::Locked)
    }

    fn session_mut(&mut self) -> Result<&mut Session, KeyringError> {
        self.session.as_mut().ok_or(KeyringError::Locked)
    }
}

impl Session {
    fn index(&self, id: WalletId) -> Result<usize, KeyringError> {
        self.contents
            .entries
            .iter()
            .position(|entry| entry.id == id.0)
            .ok_or(KeyringError::UnknownWallet)
    }
}

impl fmt::Debug for Keyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.session {
            Some(session) => write!(
                f,
                "Keyring(unlocked, {} wallets, [redacted])",
                session.contents.entries.len()
            ),
            None => f.write_str("Keyring(locked)"),
        }
    }
}

pub(crate) fn most_recent<T>(
    default: (T, Option<u64>),
    others: impl IntoIterator<Item = (T, Option<u64>)>,
) -> T {
    others
        .into_iter()
        .fold(
            default,
            |best, next| if next.1 > best.1 { next } else { best },
        )
        .0
}

pub fn check_phrase(phrase: &str, passphrase: &str) -> Result<PhraseKind, KeyringError> {
    match kind_of(&parse(phrase, passphrase, None)?) {
        WalletKind::Bip39 => Ok(PhraseKind::Bip39),
        WalletKind::Ton => Ok(PhraseKind::Ton),
        WalletKind::Key(_) | WalletKind::Watch(_) => Err(KeyringError::Damaged),
    }
}

pub fn check_key(text: &str, family: ChainFamily) -> Result<(), KeyringError> {
    key_phrase(text, family).map(drop)
}

fn key_phrase(text: &str, family: ChainFamily) -> Result<Phrase, KeyringError> {
    Ok(match family {
        ChainFamily::Evm | ChainFamily::Tron => Phrase::Key {
            key: bahaa_crypto::private_key(text)?,
            family,
        },
        ChainFamily::Ton => Phrase::TonKey {
            key: bahaa_crypto::ton_private_key(text)?,
            contract: TonContract::W5,
        },
        ChainFamily::Solana => Phrase::Key {
            key: bahaa_crypto::solana_private_key(text)?,
            family,
        },
        ChainFamily::Bitcoin => {
            let read = bahaa_crypto::bitcoin_private_key(text)?;
            Phrase::BitcoinKey {
                key: read.key,
                kind: (!read.compressed).then_some(BitcoinType::LegacyUncompressed),
            }
        }
    })
}

fn kind_of(phrase: &Phrase) -> WalletKind {
    match phrase {
        Phrase::Bip39 { .. } => WalletKind::Bip39,
        Phrase::Ton { .. } => WalletKind::Ton,
        Phrase::Key { family, .. } => WalletKind::Key(*family),
        Phrase::TonKey { .. } => WalletKind::Key(ChainFamily::Ton),
        Phrase::BitcoinKey { .. } => WalletKind::Key(ChainFamily::Bitcoin),
        Phrase::Watch { address, .. } => WalletKind::Watch(address.family()),
    }
}

fn same(
    first: &Phrase,
    first_seed: Option<&Seed>,
    second: &Phrase,
    second_seed: Option<&Seed>,
) -> bool {
    match (first.watched(), second.watched()) {
        (Some(first), Some(second)) => first == second,
        _ => {
            kind_of(first) == kind_of(second)
                && first_seed
                    .zip(second_seed)
                    .is_some_and(|(first, second)| first.expose() == second.expose())
        }
    }
}

fn parse(phrase: &str, passphrase: &str, kind: Option<PhraseKind>) -> Result<Phrase, KeyringError> {
    let ton = |mnemonic| Phrase::Ton {
        mnemonic,
        contract: TonContract::W5,
    };
    match kind {
        None => {
            let multi = Mnemonic::parse(phrase);
            let native = passphrase
                .is_empty()
                .then(|| TonMnemonic::parse(phrase).ok())
                .flatten();
            match (multi, native) {
                (Ok(_), Some(_)) => Err(KeyringError::Ambiguous),
                (Ok(mnemonic), None) => bip39(mnemonic, passphrase, false),
                (Err(_), Some(mnemonic)) => Ok(ton(mnemonic)),
                (Err(err), None) => Err(err.into()),
            }
        }
        Some(PhraseKind::Bip39) => bip39(Mnemonic::parse(phrase)?, passphrase, false),
        Some(PhraseKind::Ton) if !passphrase.is_empty() => Err(KeyringError::TonPassphrase),
        Some(PhraseKind::Ton) => Ok(ton(TonMnemonic::parse(phrase)?)),
    }
}

fn bip39(mnemonic: Mnemonic, passphrase: &str, fresh: bool) -> Result<Phrase, KeyringError> {
    payload::check_passphrase(passphrase)?;
    let mut owned = String::with_capacity(passphrase.len());
    owned.push_str(passphrase);
    Ok(Phrase::Bip39 {
        mnemonic,
        passphrase: SecretString::from(owned),
        contract: TonContract::W5,
        solana: fresh.then(SolanaPath::default),
        bitcoin: fresh.then(BitcoinType::default),
    })
}

fn seed(phrase: &Phrase) -> Result<Option<Seed>, KeyringError> {
    Ok(Some(match phrase {
        Phrase::Bip39 {
            mnemonic,
            passphrase,
            ..
        } => mnemonic.to_seed(passphrase.expose_secret()),
        Phrase::Ton { mnemonic, .. } => mnemonic.to_seed().map_err(|_| KeyringError::Damaged)?,
        Phrase::Key {
            key,
            family: ChainFamily::Solana,
        }
        | Phrase::TonKey { key, .. } => bahaa_crypto::ed25519_seed(key),
        Phrase::Key { key, .. } | Phrase::BitcoinKey { key, .. } => {
            bahaa_crypto::secp256k1_seed(key).map_err(|_| KeyringError::Damaged)?
        }
        Phrase::Watch { .. } => return Ok(None),
    }))
}

fn persist(path: &Path, session: &Session) -> Result<(), KeyringError> {
    let payload = payload::encode(&session.contents)?;
    let file = session.vault.seal(&payload)?;
    bahaa_vault::write_atomic(path, &file)?;
    Ok(())
}

pub(crate) fn private_dir(dir: &Path) -> Result<(), KeyringError> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(dir)
        .map_err(|err| KeyringError::Vault(VaultError::Io(err.kind())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_recently_used_choice_wins_and_the_default_breaks_ties() {
        let used = |w5, v4r2| most_recent((TonContract::W5, w5), [(TonContract::V4R2, v4r2)]);
        assert_eq!(used(None, None), TonContract::W5);
        assert_eq!(used(None, Some(1)), TonContract::V4R2);
        assert_eq!(used(Some(1), None), TonContract::W5);
        assert_eq!(used(Some(5), Some(9)), TonContract::V4R2);
        assert_eq!(used(Some(9), Some(5)), TonContract::W5);
        assert_eq!(used(Some(7), Some(7)), TonContract::W5);
        let picked = |used: [Option<u64>; 3]| {
            most_recent(
                (BitcoinType::NativeSegwit, used[0]),
                [
                    (BitcoinType::Legacy, used[1]),
                    (BitcoinType::NestedSegwit, used[2]),
                ],
            )
        };
        assert_eq!(picked([None, None, None]), BitcoinType::NativeSegwit);
        assert_eq!(
            picked([Some(3), Some(3), Some(3)]),
            BitcoinType::NativeSegwit
        );
        assert_eq!(picked([Some(3), Some(8), Some(5)]), BitcoinType::Legacy);
        assert_eq!(picked([None, Some(4), Some(4)]), BitcoinType::Legacy);
        assert_eq!(picked([None, None, Some(1)]), BitcoinType::NestedSegwit);
    }
}
