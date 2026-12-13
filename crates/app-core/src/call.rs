use bahaa_engine::{
    Account, Activity, Address, AppAccount, AppId, Approved, AskId, AskReview, AssetId,
    BitcoinType, Caution, ChainFamily, ConnectedApp, Contact, CustomToken, Draft, DraftId, Engine,
    EngineError, Invite, InviteId, LinkDraft, LinkId, LinkRequest, Mark, NetworkId, NewPhrase,
    PhraseKind, Point, Replace, Resolved, SecretString, SendRequest, SentTx, Settings, SolanaPath,
    Span, SwapDraft, SwapId, SwapRequest, SwapReview, TonContract, WalletId, WalletInfo,
    naming::NameRecord, swap::SwapRecord,
};

pub(crate) enum Call {
    Create(SecretString),
    Unlock(SecretString),
    Lock,
    Refresh,
    Generate(NewPhrase),
    Import(SecretString, SecretString, Option<PhraseKind>),
    ImportKey(SecretString, ChainFamily),
    Watch(Address, bool),
    SetCounted(WalletId, bool),
    Rename(WalletId, String),
    Remove(WalletId),
    CheckPassword(SecretString),
    AddAccount(WalletId),
    RemoveAccount(WalletId, u32),
    SetTonContract(WalletId, TonContract),
    SetSolanaPath(WalletId, SolanaPath),
    SetBitcoinType(WalletId, BitcoinType),
    ReceiveAddress(NetworkId, Address),
    Reveal(WalletId, SecretString),
    ChangePassword(SecretString, SecretString),
    SetSettings(Settings),
    Prepare(Box<SendRequest>),
    Replace(NetworkId, String, Replace),
    Confirm(DraftId, SecretString),
    ConfirmOrder(DraftId, SecretString),
    NameRecord(AssetId),
    FindName(String),
    PrepareLink(LinkRequest),
    ConfirmLink(LinkId, SecretString),
    PrepareSwap(SwapRequest),
    ChooseSwap(SwapId, usize),
    Cautions(Address),
    Recipient(NetworkId, Address),
    ResolveName(String, NetworkId),
    NameOf(NetworkId, Address),
    PriceHistory(AssetId, Span),
    SaveContact(Contact),
    RemoveContact(NetworkId, Address),
    AddToken(AssetId),
    RemoveToken(AssetId),
    MarkNft(AssetId, Option<Mark>),
    Picture(AssetId),
    ConnectApp(String),
    ApproveApp(InviteId, AppAccount, SecretString),
    RejectApp(InviteId),
    DisconnectApp(AppId),
    ReviewRequest(AskId),
    ApproveRequest(AskId, SecretString),
    RejectRequest(AskId),
}

pub(crate) enum Outcome {
    Done(Result<(), EngineError>),
    Generated(Result<(WalletId, SecretString), EngineError>),
    Imported(Result<WalletId, EngineError>),
    Revealed(Result<SecretString, EngineError>),
    Drafted(Result<Draft, EngineError>),
    Sent(Result<SentTx, EngineError>),
    Named(Result<NameRecord, EngineError>),
    LinkDrafted(Result<LinkDraft, EngineError>),
    Ordered(Result<SwapRecord, EngineError>),
    Cautions(Result<Vec<Caution>, EngineError>),
    Recipient(Address, Result<Vec<Caution>, EngineError>, Option<Resolved>),
    Resolved(Result<Resolved, EngineError>),
    NameOf(Address, Option<Resolved>),
    History(Span, Result<Vec<Point>, EngineError>),
    Token(Result<CustomToken, EngineError>),
    Receiving(Result<Address, EngineError>),
    Routes(Result<SwapDraft, EngineError>),
    Reviewed(Result<Box<SwapReview>, EngineError>),
    Invited(Result<Box<Invite>, EngineError>),
    Connected(Result<ConnectedApp, EngineError>),
    Asked(Result<Box<AskReview>, EngineError>),
    Approved(Result<Approved, EngineError>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Load {
    Wallets,
    Accounts,
    Activity,
    Contacts,
    Tokens,
    Settings,
    Swaps,
}

impl Load {
    pub(crate) const ALL: [Self; 7] = [
        Self::Wallets,
        Self::Accounts,
        Self::Activity,
        Self::Contacts,
        Self::Tokens,
        Self::Settings,
        Self::Swaps,
    ];
}

pub(crate) enum Loaded {
    Wallets(Vec<WalletInfo>),
    Accounts(Vec<Account>),
    Activity(Vec<Activity>),
    Contacts(Vec<Contact>),
    Tokens(Vec<CustomToken>),
    Settings(Settings),
    Swaps(Vec<SwapRecord>),
}

impl Call {
    pub(crate) fn signs(&self) -> bool {
        matches!(
            self,
            Self::Confirm(..)
                | Self::ConfirmOrder(..)
                | Self::ConfirmLink(..)
                | Self::ApproveApp(..)
                | Self::ApproveRequest(..)
        )
    }
}

pub(crate) async fn run(engine: &Engine, call: Call) -> Outcome {
    match call {
        Call::Create(password) => done(engine.create(password).await),
        Call::Unlock(password) => done(engine.unlock(password).await),
        Call::Lock => done(engine.lock().await),
        Call::Refresh => {
            engine.refresh();
            engine.refresh_nfts();
            Outcome::Done(Ok(()))
        }
        Call::Generate(words) => {
            let passphrase = SecretString::from(String::new());
            Outcome::Generated(engine.generate(words, passphrase).await)
        }
        Call::Import(phrase, passphrase, kind) => Outcome::Imported(match kind {
            Some(kind) => engine.import_as(phrase, passphrase, kind).await,
            None => engine.import(phrase, passphrase).await,
        }),
        Call::ImportKey(key, family) => Outcome::Imported(engine.import_key(key, family).await),
        Call::Watch(address, counted) => Outcome::Imported(engine.watch(address, counted).await),
        Call::SetCounted(wallet, counted) => done(engine.set_counted(wallet, counted).await),
        Call::Rename(wallet, name) => done(engine.rename_wallet(wallet, name).await),
        Call::Remove(wallet) => done(engine.remove(wallet).await),
        Call::CheckPassword(password) => done(engine.check_password(password).await),
        Call::AddAccount(wallet) => done(engine.add_account(wallet).await),
        Call::RemoveAccount(wallet, index) => done(engine.remove_account(wallet, index).await),
        Call::SetTonContract(wallet, contract) => {
            done(engine.set_ton_contract(wallet, contract).await)
        }
        Call::SetSolanaPath(wallet, path) => done(engine.set_solana_path(wallet, path).await),
        Call::SetBitcoinType(wallet, kind) => done(engine.set_bitcoin_type(wallet, kind).await),
        Call::ReceiveAddress(network, address) => {
            Outcome::Receiving(engine.receive_address(network, address).await)
        }
        Call::Reveal(wallet, password) => Outcome::Revealed(engine.reveal(wallet, password).await),
        Call::ChangePassword(old, new) => done(engine.change_password(old, new).await),
        Call::SetSettings(settings) => done(engine.set_settings(settings).await),
        Call::Prepare(request) => Outcome::Drafted(engine.prepare_send(*request).await),
        Call::Replace(network, id, how) => Outcome::Drafted(engine.replace(network, id, how).await),
        Call::Confirm(draft, password) => Outcome::Sent(engine.confirm_send(draft, password).await),
        Call::ConfirmOrder(draft, password) => {
            Outcome::Ordered(engine.confirm_order(draft, password).await)
        }
        Call::NameRecord(asset) => Outcome::Named(engine.name_record(asset).await),
        Call::FindName(name) => Outcome::Named(engine.find_name(name).await),
        Call::PrepareLink(request) => Outcome::LinkDrafted(engine.prepare_link(request).await),
        Call::ConfirmLink(draft, password) => {
            Outcome::Sent(engine.confirm_link(draft, password).await)
        }
        Call::PrepareSwap(request) => Outcome::Routes(engine.prepare_swap(request).await),
        Call::ChooseSwap(id, route) => {
            Outcome::Reviewed(engine.choose_swap(id, route).await.map(Box::new))
        }
        Call::Cautions(address) => Outcome::Cautions(engine.cautions(address).await),
        Call::PriceHistory(asset, span) => {
            Outcome::History(span, engine.price_history(asset, span).await)
        }
        Call::Recipient(network, address) => {
            let (cautions, name) =
                tokio::join!(engine.cautions(address), engine.name_of(network, address));
            Outcome::Recipient(address, cautions, name.ok().flatten())
        }
        Call::ResolveName(name, network) => {
            Outcome::Resolved(engine.resolve_name(name, network).await)
        }
        Call::NameOf(network, address) => Outcome::NameOf(
            address,
            engine.name_of(network, address).await.ok().flatten(),
        ),
        Call::SaveContact(contact) => done(engine.save_contact(contact).await),
        Call::RemoveContact(network, address) => {
            done(engine.remove_contact(network, address).await)
        }
        Call::AddToken(asset) => Outcome::Token(engine.add_token(asset).await),
        Call::RemoveToken(asset) => done(engine.remove_token(asset).await),
        Call::MarkNft(asset, mark) => done(engine.mark_nft(asset, mark).await),
        Call::Picture(asset) => {
            engine.want_picture(asset);
            Outcome::Done(Ok(()))
        }
        Call::ConnectApp(link) => Outcome::Invited(engine.connect_app(link).await.map(Box::new)),
        Call::ApproveApp(invite, account, password) => {
            Outcome::Connected(engine.approve_app(invite, account, password).await)
        }
        Call::RejectApp(invite) => done(engine.reject_app(invite).await),
        Call::DisconnectApp(app) => done(engine.disconnect_app(app).await),
        Call::ReviewRequest(ask) => Outcome::Asked(engine.review_request(ask).await.map(Box::new)),
        Call::ApproveRequest(ask, password) => {
            Outcome::Approved(engine.approve_request(ask, password).await)
        }
        Call::RejectRequest(ask) => done(engine.reject_request(ask).await),
    }
}

fn done<T>(result: Result<T, EngineError>) -> Outcome {
    Outcome::Done(result.map(drop))
}

pub(crate) async fn load(engine: &Engine, load: Load) -> Option<Loaded> {
    match load {
        Load::Wallets => engine.wallets().await.ok().map(Loaded::Wallets),
        Load::Accounts => engine.accounts().await.ok().map(Loaded::Accounts),
        Load::Activity => engine.activity().await.ok().map(Loaded::Activity),
        Load::Contacts => engine.contacts().await.ok().map(Loaded::Contacts),
        Load::Tokens => engine.tokens().await.ok().map(Loaded::Tokens),
        Load::Settings => engine.settings().await.ok().map(Loaded::Settings),
        Load::Swaps => engine.swaps().await.ok().map(Loaded::Swaps),
    }
}
